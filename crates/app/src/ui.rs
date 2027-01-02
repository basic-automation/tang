//! The search screen: home stays clean; typing shows results growing upward
//! from the search box at the bottom (layout from crates/preview).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    div, img, prelude::*, px, AnyElement, App, Context, HighlightStyle, MouseButton, MouseDownEvent, MouseUpEvent,
    canvas, LongPressEvent, RenderImage, ScrollHandle, ScrollWheelEvent, TouchPhase, SharedString, StyledText, Window, WindowBackgroundAppearance, WindowOptions,
};
use tang_android_bridge::events::{self, BridgeEvent};
use tang_android_bridge::icons::{IconKey, IconStamp, IconWorker, Handle as IconHandle, IconRgba};
use tang_android_bridge::{actions, apps as bridge_apps, build_apps, AppsCache, RawApp, RawMeta, RawShortcut};
use tang_core::menu::{menu_items, MenuFacts, MenuItem};
use tang_core::notif_model::NotifBadge;
use tang_core::layout::{self as lay, Cell, Item, Label, Layout};
use tang_core::drawer as drw;
use tang_core::motion::{self, Spring};
use tang_core::{search_all_with, settings_catalog, ActionHit, AnyHit, ProfileAction, ProfileFacts, App as LApp, AppId, Config, Hit, KeyboardMode, SettingHit, Shell, State};
use tang_theme::{Gamut, ThemeStore};
use tang_core::tang_settings::Section as TSection;
use tang_ui::{c, ca, Type, TypeExt};

use crate::popup;

#[path = "rec_view.rs"]
mod rec_view;
#[path = "mem_soak.rs"]
mod mem_soak;
#[path = "emboss_proto.rs"]
mod emboss_proto;
#[path = "wordmark_field.rs"]
mod wordmark_field;
#[path = "feed_view.rs"]
#[allow(dead_code)] // page entry points are called by the Phase 5 pager
mod feed_view;
#[path = "reader_select.rs"]
mod reader_select;
#[path = "bundle_view.rs"]
mod bundle_view;
#[path = "palette_view.rs"]
mod palette_view;
#[path = "pager_view.rs"]
mod pager_view;
#[path = "edit_view.rs"]
mod edit_view;
#[path = "tang_widgets.rs"]
mod tang_widgets;
#[path = "fx_view.rs"]
mod fx_view;
#[path = "widget_drag.rs"]
mod widget_drag;
#[path = "calendars_view.rs"]
mod calendars_view;
#[path = "backup_view.rs"]
mod backup_view;
#[path = "contacts_view.rs"]
mod contacts_view;
#[path = "web_view.rs"]
mod web_view;
#[path = "radar_view.rs"]
mod radar_view;
#[path = "models_view.rs"]
mod models_view;

#[path = "text_input.rs"]
pub(crate) mod text_input;
pub(crate) use text_input::FocusedField;
pub(crate) use tang_ui::text_field::TextFieldState;

use crate::persist::{self, Paths};

/// Safe-mode list rows (not search results).
const SAFE_ROW_H: f32 = 48.0;
/// Key prefix of safe mode's section-letter rows (never an app id).
const SAFE_SEC: &str = "\u{1}sec:";

/// Safe mode's fixed high-contrast palette: black on white whatever the
/// theme or wallpaper (design: Safe mode · theme-independent).
fn safe_theme() -> &'static tang_theme::Theme {
    static T: std::sync::OnceLock<tang_theme::Theme> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        use tang_theme::{Oklch, Rgb};
        let mut t = tang_theme::builtin("tang-light").expect("tang-light");
        let p = &mut t.palette;
        p.background = Oklch::from_rgb(Rgb(0xFFFFFF));
        p.lighter_background = Oklch::from_rgb(Rgb(0xF1F1F1));
        p.bright_foreground = Oklch::from_rgb(Rgb(0x000000));
        p.dark_foreground = Oklch::from_rgb(Rgb(0x555555));
        p.accent = Oklch::from_rgb(Rgb(0x000000));
        p.muted = Oklch::from_rgb(Rgb(0xDDDDDD));
        t
    })
}

/// The text safe mode's Report shares.
fn safe_report_text(version: &str, guard_toml: &str) -> String {
    format!("Tang crash report\nVersion: {version}\nSafe mode: on (crash-loop guard tripped)\n\nGuard state:\n{}\n", guard_toml.trim())
}
/// A search result row's height: `max(40 dp, rem(40))` (3.7 M).
fn row_h() -> f32 {
    tang_ui::results::row_height()
}
/// Slop each side of a search result row: the row element is a 48 dp hit
/// pulled back to its 40 dp pitch by negative margins (spec J).
fn row_slop() -> f32 {
    ((popup::ROW_HIT - row_h()) / 2.0).max(0.0)
}
/// Hit slop (top, bottom) for a 40 dp row: rows touch at the visual divider,
/// so a tap always goes to the row under the finger; only the list's ends
/// extend by the slop, toward padding (spec J/M condensed-row exception).
fn ends_slop(top_end: bool, bottom_end: bool, slop: f32) -> (f32, f32) {
    (if top_end { slop } else { 0.0 }, if bottom_end { slop } else { 0.0 })
}
/// Search box: fixed height so a row's position is known without measuring.
const SEARCH_H: f32 = 48.0;
/// Space under the search box (mb_4), above it (mt_2), and the results panel's py_1.
const SEARCH_MB: f32 = 16.0;
const SEARCH_MT: f32 = 8.0;
const PANEL_PY: f32 = 4.0;
const ICON: f32 = 32.0;
/// A result row's name: kept whole while it fits, else it is the one that ellipsizes.
/// It is always able to ellipsize (min_w_0 + text_ellipsis) so a measuring
/// miss can never hard-clip it; companions are `flex_none`, so only the name gives.
fn name_el(_fits: bool, color: gpui::Rgba) -> gpui::Div {
    div().whitespace_nowrap().text_color(color).flex_shrink(1.0).min_w_0().overflow_hidden().text_ellipsis()
}

/// Advance width of `text` as ramp style `ty` draws it (shaped, not counted).
/// Callers pass the same `Type` the element renders with.
fn text_w(window: &mut Window, text: &str, ty: Type) -> f32 {
    tang_ui::measure(window, text, ty)
}

/// Width of a `tang_ui::tag`: px_2 each side, 1 dp border each side, rem(10) text.
fn tag_w(window: &mut Window, text: &str) -> f32 {
    // px_2 is rems(0.5) per side, so it grows with the font scale.
    text_w(window, text, Type::Details) + 2.0 * 0.5 * f32::from(tang_ui::rem_size()) + 2.0
}

/// Reduce motion follows the animator duration scale on the device: scale 0
/// ("Remove animations" / developer option) means every component renders
/// end states only (`tang_ui::pill::reduce_motion()`), e.g. the pill caret's noodle (3.7 D).
/// The desktop preview drives `set_reduce_motion` itself, so it is left alone there.
/// Pure motion scale: `anim_scale`, or 0 under reduce motion.
/// Motion time scale (tang-motion `MotionEnv::time_scale`): the animator
/// duration scale, halved under reduce motion, floored at 0.25. Never 0:
/// reduce motion shortens, it never cuts ("nothing pops").
pub(crate) fn motion_k(anim_scale: f32, reduce: bool) -> f32 {
    tang_motion::MotionEnv::new(reduce, anim_scale).time_scale()
}

/// The frame's vsync stamp from gpui-mobile, or a monotonic fallback (host).
/// Bounds a [`tang_ui::flip::Flip`] list recorded in prepaint (layout
/// position: the row's own FLIP offset is taken back out).
type FlipRec<K> = std::rc::Rc<std::cell::RefCell<Vec<(K, [f32; 4])>>>;

/// Prepaint probe for one FLIP row: absolutely fills the row and records
/// its laid-out bounds (minus the offset it is drawn with this frame).
fn flip_probe<K: Clone + 'static>(rec: (FlipRec<K>, K), fx: tang_ui::flip::RowFx) -> gpui::Canvas<()> {
    canvas(
        move |b, _, _| {
            let (x, y): (f32, f32) = (b.origin.x.into(), b.origin.y.into());
            rec.0.borrow_mut().push((rec.1.clone(), [x - fx.dx, y - fx.dy, b.size.width.into(), b.size.height.into()]));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Key for [`LauncherView::tog`] from anything hashable.
fn tkey(x: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

fn frame_stamp() -> tang_motion::FrameStamp {
    #[cfg(target_os = "android")]
    if let Some(s) = gpui_mobile::android::frame_stamp() {
        return tang_motion::FrameStamp { vsync_ns: s.vsync_ns, present_ns: None, interval_ns: s.interval_ns, frame_index: s.frame_index };
    }
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let ns = EPOCH.get_or_init(Instant::now).elapsed().as_nanos() as i64;
    tang_motion::FrameStamp { vsync_ns: ns, present_ns: None, interval_ns: 0, frame_index: (ns / 1_000_000) as u64 }
}

fn sync_reduce_motion(anim_scale: f32, cx: &mut App) {
    if cfg!(target_os = "android") {
        // Source of truth is the pill atomic (motion-entrances §2.4). gpui's
        // own flag stays off: gpui cuts `with_animation`/`with_spring` to their
        // end state under it, and reduce motion must shorten, never cut.
        let on = tang_ui::pill::reduce_motion_for(anim_scale);
        cx.set_reduce_motion(false);
        tang_ui::pill::set_reduce_motion(on);
    }
}

/// A widget move riding an edit-mode pan that never reported its end drops
/// after resting this long (an aiming pause is well under it).
const WDRAG_PAN_REST: Duration = Duration::from_millis(1500);

/// Icons are rasterised once at the largest size any surface draws (home grid).
const ICON_MAX: f32 = 48.0;
fn launch_from(v: &mut LauncherView, id: &AppId, p: gpui::Point<gpui::Pixels>, cx: &mut Context<LauncherView>) {
    let scale = gpui_mobile::android::jni::platform().and_then(|p| p.primary_window()).map(|w| w.scale_factor()).unwrap_or(1.0);
    let width = v.geo.x0 * 2.0 + v.geo.cell_w * v.geo.cols as f32;
    v.launch_id(id, p.y.into(), scale, width, cx);
}

/// Window-wide follower for a long press that may become a drag: moves and
/// ends arrive here wherever the finger goes.
fn drag_tracker(entity: gpui::WeakEntity<LauncherView>) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let entity = entity.clone();
            window.on_mouse_event(move |e: &LongPressEvent, phase, _window, cx| {
                if !phase.bubble() || e.phase == TouchPhase::Started {
                    return;
                }
                let Some(entity) = entity.upgrade() else { return };
                entity.update(cx, |v, cx| match e.phase {
                    _ if v.preview.is_some() => {
                        v.preview_at(e.position, e.phase == TouchPhase::Ended, e.phase == TouchPhase::Cancelled, cx);
                        cx.notify();
                    }
                    // A widget lifted from the picker / a Tang widget (edit-mode pans route via edit_pan).
                    TouchPhase::Moved if v.wdrag.as_ref().is_some_and(|d| d.pan.is_none()) => {
                        if v.widget_drag_move(e.position) {
                            cx.notify();
                        }
                    }
                    TouchPhase::Ended if v.wdrag.as_ref().is_some_and(|d| d.pan.is_none()) => {
                        v.widget_drag_end(Some(e.position), cx);
                        cx.notify();
                    }
                    _ if v.wdrag.as_ref().is_some_and(|d| d.pan.is_none()) => {
                        v.widget_drag_end(None, cx);
                        cx.notify();
                    }
                    // A long press nobody turned into a drag: nothing to move or end.
                    _ if v.drag.is_none() => {}
                    TouchPhase::Moved => {
                        if v.drag_move(e.position) {
                            cx.notify();
                        }
                    }
                    TouchPhase::Ended => {
                        v.drag_end(Some(e.position), cx);
                        cx.notify();
                    }
                    _ => {
                        v.drag_end(None, cx);
                        cx.notify();
                    }
                });
            });
        },
    )
}

/// Grid / dock label: P size (12) in rems, so it follows the system font
/// size like the GrapheneOS launcher; plain text, no chip.
const LABEL_TEXT: f32 = 12.0;
/// Label line height at font scale 1; the cell grows with the font scale.
const LABEL_H: f32 = 20.0;

fn label_h() -> f32 {
    LABEL_H * tang_ui::font_scale()
}
const DOCK_GAP: f32 = 8.0;

/// Dot diameter for an icon `icon` dp across (the pre-count badge size).
fn notif_dot_size(icon: f32) -> f32 {
    (icon * 0.25).clamp(8.0, 12.0)
}

/// Height of a count badge. Larger than the dot so one line of `Type::Label`
/// digits fits legibly (ROADMAP Phase 12: counts stay legible at small tiles).
const NOTIF_COUNT_H: f32 = 14.0;

/// The notification badge at rest, anchored to the icon's top-right corner:
/// the plain dot for one notification, the count for several. `None` for no
/// notification.
fn notif_badge_rest(t: &tang_theme::Theme, badge: NotifBadge, icon: f32) -> Option<gpui::Div> {
    match badge {
        NotifBadge::None => None,
        NotifBadge::Dot => {
            // motion: static (the live tile's dot, carried into its fade-out)
            let dot = notif_dot_size(icon);
            Some(div().absolute().top(px(-1.0)).right(px(-1.0)).size(px(dot)).rounded(px(dot)).bg(c(t.accent())).border_2().border_color(c(t.surface())))
        }
        NotifBadge::Count(label) => Some(notif_count_chip(t, label, NOTIF_COUNT_H, 1.0).top(px(-1.0)).right(px(-1.0))),
    }
}

/// The notification badge scaled by `s` (0 → gone, 1 → at rest), popping from
/// its own centre like the dot always has.
fn notif_badge(t: &tang_theme::Theme, badge: NotifBadge, icon: f32, s: f32) -> Option<gpui::Div> {
    let s = s.clamp(0.0, 1.0);
    if s <= 0.0 {
        return None;
    }
    match badge {
        NotifBadge::None => None,
        NotifBadge::Dot => {
            let dot = notif_dot_size(icon);
            let ds = dot * s;
            let o = -1.0 + (dot - ds) / 2.0;
            Some(div().absolute().top(px(o)).right(px(o)).size(px(ds)).rounded(px(ds)).opacity(s).bg(c(t.accent())).border_2().border_color(c(t.surface())))
        }
        NotifBadge::Count(label) => {
            let h = NOTIF_COUNT_H * s;
            let o = -1.0 + (NOTIF_COUNT_H - h) / 2.0;
            Some(notif_count_chip(t, label, h, s).opacity(s).top(px(o)).right(px(o)))
        }
    }
}

/// Minimum width of the count chip: tall-enough circle for one glyph, 4 dp
/// wider per extra glyph. DM Mono is monospace, so this needs no measurement.
fn notif_count_w(label: &str, h: f32) -> f32 {
    h + 4.0 * label.chars().count().saturating_sub(1) as f32
}

/// Accent pill `h` dp tall with `label` in the surface colour, scaled by `s`.
fn notif_count_chip(t: &tang_theme::Theme, label: &str, h: f32, s: f32) -> gpui::Div {
    div()
        .absolute()
        .h(px(h))
        .min_w(px(notif_count_w(label, h)))
        .px(px(2.0 * s))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(h / 2.0))
        .bg(c(t.accent()))
        .text_color(c(t.bg()))
        .text_size(tang_ui::rem(Type::Label.size() * s))
        .font_family(Type::Label.family())
        .font_weight(Type::Label.weight())
        .child(label.to_string())
}

/// Height of one dock row: an unlabelled tile (icon box + its hard shadow).
/// Fixed, so an empty or emptying row never collapses.
fn dock_row_height(dock_icon: f32) -> f32 {
    dock_icon + tang_ui::icon::motion::SHADOW
}
/// Room above the dock (between the home grid and the top dock row).
const DOCK_PAD_TOP: f32 = 16.0;
/// The page dots' pill, and the room home gives it beyond the swipe hint's.
const DOTS_H: f32 = 24.0;
const DOTS_ROOM: f32 = 12.0;
/// Room under the dock; with SEARCH_MT (8, the pill body's top margin) this
/// leaves 16 dp between the dock icons and the pill body.
const DOCK_PAD_BOTTOM_BASE: f32 = 8.0;
/// Under the v2 paper look the glass pill reaches 12 dp past the icons, and
/// the design keeps a 16 dp gap from it to the command bar.
fn dock_pad_bottom() -> f32 {
    if tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) { DOCK_PAD_BOTTOM_BASE + 10.0 } else { DOCK_PAD_BOTTOM_BASE }
}
const LONG_PRESS: Duration = Duration::from_millis(450);
const STALE_LIST: Duration = Duration::from_secs(300);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}


/// Wordmark face (SIL OFL 1.1, Google Fonts). Bundled so the static
/// wordmark matches the mockup on every device.
static SHRIKHAND: &[u8] = include_bytes!("../assets/fonts/Shrikhand-Regular.ttf");
/// Type ramp faces (SIL OFL 1.1, Google Fonts): H2–H4 Righteous, P/Details/Label DM Mono.
static RIGHTEOUS: &[u8] = include_bytes!("../assets/fonts/Righteous-Regular.ttf");
static DM_MONO: &[u8] = include_bytes!("../assets/fonts/DMMono-Regular.ttf");
/// Code face (SIL OFL 1.1, The Fira Code Project Authors): the code editor (rules files, scripts). Latin/Greek/Cyrillic/symbols subset, ligatures kept.
static FIRA_CODE: &[u8] = include_bytes!("../assets/fonts/FiraCode-Regular.ttf");

pub fn launch(cx: &mut App) {
    let fonts = [SHRIKHAND, RIGHTEOUS, DM_MONO, FIRA_CODE].map(std::borrow::Cow::Borrowed).to_vec();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        log::error!("load fonts: {e:#}");
    }
    let opts = WindowOptions { window_background: WindowBackgroundAppearance::Transparent, ..Default::default() };
    if let Err(e) = cx.open_window(opts, |_w, cx| cx.new(LauncherView::new)) {
        log::error!("open_window: {e:#}");
    }
}

/// The launcher root view, for the desktop runner (`crates/desktop`), which
/// opens its own phone-sized window with the fake wallpaper behind it.
#[cfg(not(target_os = "android"))]
pub(crate) fn root_view(cx: &mut App) -> gpui::AnyView {
    let fonts = [SHRIKHAND, RIGHTEOUS, DM_MONO, FIRA_CODE].map(std::borrow::Cow::Borrowed).to_vec();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        log::error!("load fonts: {e:#}");
    }
    cx.new(LauncherView::new).into()
}

/// Screen-edge margin of the widget edit bar (and its gap to the spacer).
const WEDIT_BAR_MARGIN: f32 = 8.0;

/// The open long-press menu.
struct Menu {
    id: AppId,
    /// The long-pressed instance (home cell, dock slot, folder entry);
    /// None from the drawer and search, which offer no Remove (Launcher3).
    from: lay::Instance,
    /// Centre y (logical px) of the pressed row; the menu is anchored to it.
    y: f32,
    /// Centre x of a home / dock / drawer tile; None for full-width result rows.
    x: Option<f32>,
    items: Vec<MenuItem>,
    shortcuts: Vec<RawShortcut>,
    /// Shortcut icons, parallel to `shortcuts`.
    icons: Vec<Option<Arc<RenderImage>>>,
    opened: Instant,
    /// Results-area height it was anchored in; a change (keyboard shown or
    /// hidden, rotation) moves the row, so the menu is dropped.
    layout: Option<i32>,
    /// Set when dismissed; the menu is dropped once the close animation ends.
    closing: Option<Instant>,
    /// Permissions tab shown instead of Actions.
    perms_tab: bool,
    /// The scrolling list (either tab), for the scroll cue.
    scroll: ScrollHandle,
    /// Footer round buttons (spec O): finger down on button n, and the
    /// last release (ripple + glyph moment play from it).
    btn_down: Option<usize>,
    btn_released: Option<(usize, Instant)>,
    /// Closed by tapping an item (spec Q: 120 ms close) rather than dismissed.
    close_tap: bool,
    /// Spec Q tab switch: where the pill started (tab slots; mid-travel on a
    /// re-tap), whether it interrupted a running switch, and when.
    tab_from: f32,
    tab_retap: bool,
    tab_changed_at: Option<Instant>,
    /// Spec Q drag lift: shortcut row n long-pressed (held for a drag) at.
    held: Option<(usize, Instant)>,
    /// Spec Q drop: the held row's drag ended at; its lift settles on SETTLE_SPRING.
    dropped: std::cell::Cell<Option<(usize, Instant)>>,
    /// Spec Q overscroll: finger travel past either end (dp, signed; + = pulled down),
    /// the last such event, and the spring back (from offset, released at).
    overscroll: f32,
    over_last: Option<Instant>,
    over_release: Option<(f32, Instant)>,
    /// Spec Q: a disabled action was tapped; the card shakes from here.
    reject_at: Option<Instant>,
    /// Hide can't edit config.toml (unreadable or unsafe): its button is disabled.
    hide_blocked: bool,
    /// Spec Q: the card's painted bounds; a held shortcut only lifts into
    /// pin-to-home once the finger leaves them.
    card: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
}

impl Menu {
    /// Spec Q overscroll: accumulate finger travel past either end of the
    /// list; release on the touch's end.
    fn overscroll_event(&mut self, e: &ScrollWheelEvent) {
        if e.touch_phase == TouchPhase::Ended {
            if self.overscroll != 0.0 {
                self.over_release = Some((popup::overscroll_offset(self.overscroll), Instant::now()));
                self.overscroll = 0.0;
            }
            return;
        }
        let dy = f32::from(e.delta.pixel_delta(px(16.0)).y);
        let off = -f32::from(self.scroll.offset().y);
        let max = f32::from(self.scroll.max_offset().y);
        let o = self.overscroll;
        let next = if o != 0.0 {
            // Already past an end: travel back toward it first, never across.
            let n = o + dy;
            if n.signum() != o.signum() { 0.0 } else { n }
        } else if (off <= 0.5 && dy > 0.0) || (off >= max - 0.5 && dy < 0.0) {
            dy
        } else {
            0.0
        };
        if next != 0.0 {
            self.over_release = None;
            self.over_last = Some(Instant::now());
        }
        self.overscroll = next;
    }
}

/// Where home and dock were laid out in the last frame (logical px), for
/// hit-testing a drag.
/// Side gutter of the home grid (`px_3`): the live grid and the neighbour
/// page's widget slots both offset cells by it.
const GRID_GUTTER: f32 = 12.0;

#[derive(Debug, Clone, Copy, Default)]
struct Geo {
    x0: f32,
    grid_y0: f32,
    cell_w: f32,
    cell_h: f32,
    cols: u32,
    rows: u32,
    /// Top of the home area (status bar inset), window px.
    top: f32,
    /// Left inset, window px.
    left: f32,
    /// Top of the search pill; dock row 0 sits right above it.
    pill_top: f32,
    /// Bottom of the bottom dock row (pill_top minus the room under the dock).
    dock_bottom: f32,
    dock_top: f32,
    slot_w: f32,
    dock_row_h: f32,
}

/// A long-pressed icon that may turn into a drag.
/// The folder card's visual (motion-polish item 3). `folder_open` keeps
/// meaning "the card is interactive" and clears at once on close; this lives
/// on (non-occluding, not hit-testable) until the close settles.
struct FolderMotion {
    id: String,
    /// 0 = icon, 1 = card; PAGE_SPRING open, CLOSE_SPRING close.
    p: Spring,
    /// FADE_SPRING: scrim alpha 0x8c·scrim, title fade.
    scrim: Spring,
    opened_at: Instant,
    closing: bool,
    /// The catch bounce fired (first frame p ≤ 0 on close).
    caught: bool,
    /// Where the opening tap landed (window dp); None = the face centre.
    press: Option<(f32, f32)>,
    /// Ring page shown, when it last changed, and the swipe's side.
    page: usize,
    page_at: Option<Instant>,
    page_dir: f32,
    /// Scrim touch-down (tap) and the sideways pan so far (swipe pages).
    down: Option<(f32, f32)>,
    pan_dx: f32,
    /// Page count of the last layout (read by the swipe handler).
    pages: std::cell::Cell<usize>,
    /// Last layout and the inputs it was computed from (layout is not per-frame cheap).
    layout: std::cell::RefCell<Option<(String, tang_core::radial::RadialLayout)>>,
}

/// Ring page change slide/fade, ms; centre burst, ms.
const RING_PAGE_MS: f32 = 180.0;
const RING_BURST_MS: f32 = 360.0;
/// Approved copy (docs/copy/tang-copy.md).
const RING_PAGES_HINT: &str = "SWIPE FOR THE REST OF THE GANG";

/// Where the welcome-back wiggle lands (resolved when it arms).
#[derive(Clone, Debug, PartialEq)]
enum WiggleTarget {
    /// Home grid data row of the shown page.
    Cell(u32),
    Dock,
    Folder(String),
}

/// Welcome back on return home (motion-polish item 2).
#[derive(Default)]
struct Welcome {
    /// Set on a successful app launch (not settings / shortcuts).
    launched: Option<(AppId, Instant)>,
    /// Rows render in the start pose (hidden under the app).
    posed: bool,
    /// Start of the rise.
    at: Option<Instant>,
    wiggle: Option<WiggleTarget>,
    /// The launched app (its tile gets the burst).
    wiggle_app: Option<AppId>,
    /// No source yet: Tang has no ACTION_SCREEN_OFF hook (see spec deviation).
    screen_off_since_launch: bool,
}

/// Delay from resume to the rise (measure: device check 2).
const WELCOME_DELAY: Duration = Duration::from_millis(0);
/// The wiggle lands this long after its row starts rising.
const WIGGLE_AFTER: Duration = Duration::from_millis(120);

#[derive(Clone, Copy, Default)]
struct IconMoments {
    launch: Option<Instant>,
    settle: Option<Instant>,
    reject: Option<Instant>,
}

/// Icon / folder drag resting over an occupied home or dock cell (Launcher3
/// reorder alarm): after `REORDER_TIMEOUT` the neighbours slide aside
/// (preview only, through the home cells' FLIP); leaving the cell, a page
/// flip, cancel or the drop put the snapshot back first.
struct IconReorder {
    target: lay::Target,
    since: Instant,
    /// Applied preview: workspace, grid page index, its cells and the dock before.
    snap: Option<lay::ReorderSnap>,
}

/// Launcher3 `prepareToUndoDelete`: a removal waits behind an Undo
/// snackbar; the save and the widget host cleanup (`deleteAppWidgetId`)
/// happen only when it times out, or when another removal or layout save
/// replaces it.
struct PendingRemoval {
    /// The layout just before the removal (Undo puts it back).
    before: lay::Layout,
    /// Widgets whose host side is freed on commit: (id, provider).
    widgets: Vec<(i32, String)>,
    /// Snackbar shown since / dismissed at (exit animation).
    at: Instant,
    token: u64,
    /// Last touch down / up anywhere while the bar was up: the countdown
    /// restarts from it, and never runs out under a finger.
    touched: Option<Instant>,
}

/// An app dragged inside the open folder ring (Launcher3 `Folder.onDragOver`).
struct FolderDrag {
    /// Ring slot (index on the shown page) under the finger, and since when.
    slot: Option<(usize, Instant)>,
    /// Finger left the ring at (the folder closes after FOLDER_EXIT).
    outside_since: Option<Instant>,
    /// The folder icon's target when the drag opened it by hovering (M5).
    opened_from: Option<lay::Target>,
    /// Ring index (whole folder) an outside app lands at on drop: the slot
    /// under the finger after the rest (Launcher3 in-folder drop).
    join_at: Option<usize>,
}

/// Launcher3 `Folder.REORDER_DELAY`: rest on a slot before the apps shift.
const FOLDER_REORDER_DELAY: Duration = Duration::from_millis(250);
/// Launcher3 `Folder.ON_EXIT_CLOSE_DELAY`: the folder closes this long after the drag leaves it.
const FOLDER_EXIT: Duration = Duration::from_millis(400);
/// Launcher3 `FolderIcon.ON_OPEN_DELAY`: hover a folder icon this long and it opens.
const FOLDER_OPEN_DELAY: Duration = Duration::from_millis(800);
/// Ring slot slide when the folder's apps reorder.
const FOLDER_SLIDE: Duration = Duration::from_millis(200);

/// Repeat page turns while still held at the edge (Launcher3 ~750 ms).
const PAGE_TURN_REPEAT: Duration = Duration::from_millis(750);

/// Launcher3 snackbar timeout before a removal is committed.
const UNDO_TIMEOUT: Duration = tang_core::shell::UNDO_TIMEOUT;
/// Snackbar rise / fade.
const SNACK_ANIM: Duration = Duration::from_millis(200);

struct Drag {
    item: Item,
    from: lay::Source,
    start: gpui::Point<gpui::Pixels>,
    pos: gpui::Point<gpui::Pixels>,
    /// Past the touch slop: menu closed, icon follows the finger.
    lifted: bool,
    /// C32: when it lifted (the ghost left in the cell dims from here).
    lifted_at: Option<Instant>,
}

/// A finger tracking the drawer sheet (open from home, or close from the top).
struct SheetTrack {
    start: gpui::Point<gpui::Pixels>,
    /// Sheet position when the finger went down.
    base: f32,
    accum: f32,
    samples: std::collections::VecDeque<(Instant, f32)>,
}

/// Drawer A–Z rail column width (dp): a full 48 dp touch column that the
/// grid reserves, so no icon or label ever sits under it.
const RAIL_W: f32 = 48.0;
/// Drawer: space under the recent apps' glass.
const RECENT_GAP: f32 = 16.0;
/// Drawer: a section header's band above its first row, and the gap above its letter.
const SECTION_H: f32 = 72.0;
const SECTION_GAP: f32 = 12.0;

/// Rail scrub in progress: pan start (pans report their start position) + travel.
struct Scrub {
    start_y: f32,
    accum: f32,
    letter: char,
}

/// Icons picker (Phase 6): Original · Tinted · installed packs with coverage.
#[derive(Clone)]
struct IconPicker {
    /// (package, label, covered, total)
    packs: Vec<(String, String, usize, usize)>,
    /// Apps with a monochrome layer / launchable apps.
    mono: (usize, usize),
    loading: bool,
}

/// Weather opt-in sheet (Phase 6): a draft of the prefs until Turn on.
#[derive(Clone)]
struct WeatherSheet {
    draft: tang_core::weather::WeatherPrefs,
    /// Typed city while the Location row is being edited.
    query: TextFieldState,
    editing: bool,
    places: Vec<tang_core::weather::Place>,
    /// "Looking up…", "No match", …
    status: Option<&'static str>,
}

/// Long-press on empty home: Add: The Lowdown / Add: Tang wordmark (only
/// when removed) · Widgets · Wallpaper Thang · Shape that thang · Home settings.
#[derive(Clone)]
struct HomeMenu {
    at: gpui::Point<gpui::Pixels>,
}

/// Read-aloud speed bounds for the slider: 0.1x … 4x by tenths (user, 2026-11-30).
pub(crate) const RATE_MIN_TENTHS: u32 = 1;
pub(crate) const RATE_MAX_TENTHS: u32 = 30;
pub(crate) fn rate_tenths(r: f32) -> u32 { ((r * 10.0).round() as u32).clamp(RATE_MIN_TENTHS, RATE_MAX_TENTHS) }
pub(crate) fn rate_label_tenths(n: u32) -> String { format!("{:.1}x", n as f32 / 10.0) }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SliderKey {
    Cols,
    DrawerCols,
    DockIcons,
    /// Read-aloud speed in tenths (1 = 0.1x … 40 = 4x).
    ReadRate,
}


/// Drawer profile tabs (shown only when there is a work profile or a private space).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum DrawerTab {
    #[default]
    Personal,
    Work,
    Private,
}

/// What a pan in widget edit mode is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
enum EditOp {
    Edge(tang_core::reorder::ResizeEdge),
}

/// A placed app widget in edit mode (long-press): move / resize / remove.
pub(crate) struct WidgetEdit {
    id: i32,
    /// Pan in progress: op, pan start, accumulated (dx, dy).
    pan: Option<(EditOp, gpui::Point<gpui::Pixels>, f32, f32)>,
    /// Candidate placement while panning: data (row, col) — row may be
    /// negative (above the first used row) — and span (w, h).
    cand: Option<(i32, u32, u32, u32)>,
    /// Momentum after a finished pan arrives with this start: ignored.
    done: Option<gpui::Point<gpui::Pixels>>,
    last: Instant,
}

/// Launcher3 drop targets along the top while an item is lifted: Remove
/// and Uninstall only (App info lives in the long-press popup).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DropTarget {
    Remove,
    Uninstall,
}

/// Scaled touch slop (ViewConfiguration default 8 dp).
const TOUCH_SLOP: f32 = 8.0;

struct LauncherView {
    paths: Paths,
    config: Config,
    config_mtime: SystemTime,
    state: State,
    state_dirty: bool,
    layout: Layout,
    layout_writer: persist::Writer,
    layout_dirty: bool,
    /// Home grid (columns, rows) as last laid out, for pinning from menus.
    home_dims: (u32, u32),
    geo: Geo,
    drag: Option<Drag>,
    /// Dense home grid: press-and-hold preview (app under the finger, finger pos).
    preview: Option<(AppId, lay::Instance, gpui::Point<gpui::Pixels>)>,
    preview_since: Instant,
    /// ViewConfiguration long-press timeout (ms).
    long_press_ms: u32,
    drop_targets: Vec<DropTarget>,
    /// Drawer grid offset held fixed while a sheet pan (and its momentum) runs.
    pinned_grid: Option<gpui::Point<gpui::Pixels>>,
    /// Momentum of a finished rail scrub (same start position): ignored.
    rail_ignore: Option<gpui::Point<gpui::Pixels>>,
    /// A pan on the rail not yet judged scrub vs swipe-down (start, t0, Σdx, Σdy).
    rail_pending: Option<(gpui::Point<gpui::Pixels>, Instant, f32, f32)>,
    /// A pan that started on the rail but is the drawer's close swipe (L210):
    /// the rail lets it bubble to the sheet's handler.
    rail_pass: Option<gpui::Point<gpui::Pixels>>,
    /// Rows above the A–Z grid in the drawer (suggestions + divider).
    suggest_rows: usize,
    /// App tiles painted this frame (for the dense preview's hit-test).
    tile_bounds: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Bounds<gpui::Pixels>, AppId, lay::Instance)>>>,
    /// App tile icons painted this frame: the menu's anchor and its redraw above the scrim.
    icon_bounds: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Bounds<gpui::Pixels>, AppId)>>>,
    /// `icon_bounds` clipped to what is visible, same order (a11y only).
    icon_clip: std::rc::Rc<std::cell::RefCell<Vec<gpui::Bounds<gpui::Pixels>>>>,
    icon_clip_anchor: Vec<gpui::Bounds<gpui::Pixels>>,
    /// `icon_bounds` from the previous frame (read while this one renders).
    icon_anchor: Vec<(gpui::Bounds<gpui::Pixels>, AppId)>,
    /// Index in `icon_bounds` where the open drawer's tiles start (painted this frame).
    drawer_tiles_from: std::rc::Rc<std::cell::Cell<Option<usize>>>,
    drawer_anchor_from: Option<usize>,
    /// Widget edit mode: last position of the claimed 2-D touch drag.
    edit_touch_last: std::rc::Rc<std::cell::Cell<Option<gpui::Point<gpui::Pixels>>>>,
    /// Edit mode: where a press off the widget began (a tap there ends the edit).
    edit_tap_from: Option<gpui::Point<gpui::Pixels>>,
    /// TalkBack virtual nodes (3.7 K).
    a11y: crate::a11y::A11y,
    /// Result-row icons painted this frame (visible part): launch-animation sources (I).
    row_icons: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Bounds<gpui::Pixels>, AppId)>>>,
    /// `row_icons` from the previous frame.
    row_icon_anchor: Vec<(gpui::Bounds<gpui::Pixels>, AppId)>,
    /// Drawer sheet: 0 closed, 1 open.
    drawer: Spring,
    home_menu: Option<HomeMenu>,
    /// Daily-driver soak log (soak.toml): what the soak gates are judged on.
    soak: tang_core::soak::Soak,
    soak_writer: persist::Writer,
    /// The Lowdown lines (Phase 6); refreshed only while home is visible.
    lowdown: Option<tang_core::lowdown::Lowdown>,
    /// Drawn H2 width of lowdown strings, keyed by (text, rem bits): the
    /// width fit measures each frame without reshaping.
    lowdown_widths: std::cell::RefCell<(u32, HashMap<String, f32>)>,
    /// Long-press menu on the lowdown, anchored at this point.
    lowdown_menu: Option<gpui::Point<gpui::Pixels>>,
    /// Set: `lowdown_menu` shows this busy time's preview card, not the menu.
    busy_peek: Option<tang_core::lowdown::Busy>,
    /// The day bar's groove on screen.
    day_bar_at: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Cached forecast from the weather job's file (only when weather is on).
    forecast: Option<tang_core::weather::Forecast>,
    weather_sheet: Option<WeatherSheet>,
    weather_details: bool,
    /// Phase 9 Day sheet (tap the Lowdown brief): rest of today, alarm, hourly weather.
    day_sheet: bool,
    /// Facts behind the current lowdown, kept for the Day sheet.
    lowdown_facts: Option<tang_core::lowdown::Facts>,
    /// The shown headline's mute key, for "Not this thang" (None: the date).
    lowdown_top: Option<tang_core::lowdown::MuteKey>,
    /// The smart cache behind the current lowdown (related reads, Between pick).
    lowdown_cache: Option<tang_feed::lowdown_smart::Cache>,
    /// Signals behind the current lowdown (the ranking-script preview re-ranks with them).
    lowdown_signals: Option<tang_core::lowdown::Signals>,
    /// The screen-off reminder last scheduled (at ms, text); None = none scheduled.
    lowdown_reminder: Option<(i64, String)>,
    /// Ranking-script errors / overruns since launch (logged as a count only).
    lowdown_script_fallbacks: u32,
    /// The last headline logged as shown (kind + key), so each change logs once.
    lowdown_logged: Option<(tang_core::lowdown::CandidateKind, Option<tang_core::lowdown::MuteKey>)>,
    /// Calendars sheet (docs/design/calendars.md).
    calendars: Option<calendars_view::CalSheet>,
    /// Config import: diff sheet; a SAF pick is out.
    config_import: Option<backup_view::ImportSheet>,
    config_picking: bool,
    contacts: contacts_view::ContactsState,
    web: web_view::WebState,
    /// Wallpaper id the top-strip sample was measured for; re-check when dirty.
    wall_sampled: Option<i32>,
    wall_sample_dirty: bool,
    /// Colour of the lowdown's event source (rolls with the event).
    lowdown_colour: Option<u32>,
    /// Last calendars page depth (push direction).
    cal_depth: u8,
    /// (style, accent, surface) last sent to the icon renderer.
    icon_style_applied: Option<(String, u32, u32, u32)>,
    /// A default-theme switch waiting for its icons (one-frame switch):
    /// the new style's icons fill here while the old set stays on screen,
    /// then colours, wallpaper and icons commit together.
    theme_stage: Option<ThemeStage>,
    /// Components the active icon pack covers (empty unless a pack is on).
    pack_covers: std::collections::HashSet<(String, String)>,
    icon_picker: Option<IconPicker>,
    /// Start y of a pointer press on a Phase 6 bottom sheet (swipe down closes).
    sheet_swipe: Option<f32>,
    /// A swipe closed a Phase 6 sheet: home ignores pan events until that
    /// gesture ends (its position is the finger's, so it can't be matched).
    swallow_pan: Option<Instant>,
    /// Home saw this pan's Started: only such pans may turn pages, open the
    /// drawer or pull the shade (a pan that began on a sheet / menu keeps
    /// arriving here after that sheet closes).
    home_pan_live: bool,
    /// Long-pressed widget's menu (anchor point).
    widget_menu: Option<gpui::Point<gpui::Pixels>>,
    /// Which widget the menu is for: None = wordmark, Some(id) = app widget.
    widget_target: Option<i32>,
    /// App widget slots laid out this frame: (id, [x, y, w, h] logical px).
    widget_rects: Vec<(i32, [f32; 4])>,
    /// What was last sent to WidgetHost (physical px) and whether shown.
    widget_sent: Vec<(i32, [i32; 4])>,
    widgets_shown: Option<bool>,
    widget_picker: Option<Vec<tang_android_bridge::widget_providers::Provider>>,
    widget_picker_scroll: ScrollHandle,
    /// Home menu workspace pill tab (scrolls sideways when it overflows).
    ws_tabs_scroll: ScrollHandle,
    /// Picker limited to one app's widgets (from its popup).
    widget_picker_pkg: Option<String>,
    /// Provider previews for the picker, by provider.
    widget_previews: HashMap<String, Arc<RenderImage>>,
    /// Drop target under the dragged icon last frame (haptic on entering one).
    bar_hover: std::cell::Cell<Option<DropTarget>>,
    /// Last wallpaper (x, step) sent (parallax); sent again only on change.
    wall_offsets: Option<(f32, f32)>,
    /// Theme picker card thumbnails by (theme id, background); `None` while decoding.
    pick_thumbs: std::rc::Rc<std::cell::RefCell<HashMap<(String, usize), Option<Arc<RenderImage>>>>>,
    /// Widget being bound / configured: (id, provider, rows).
    pending_widget: Option<widget_drag::PendingWidget>,
    /// Leaked AppWidgetHost ids were reconciled against the layout once.
    widgets_reconciled: bool,
    /// A widget lifted from the picker or moved in edit mode (widget_drag.rs).
    wdrag: Option<widget_drag::WidgetDrag>,
    /// Footprint ring springing between cells while a widget is lifted.
    /// Lifted widget's footprint spring (own state: never inherits a resize's).
    wdrag_cell_anim: std::cell::RefCell<Option<([f32; 4], [f32; 4], Instant)>>,
    /// Dropped ghost gliding from the finger to its cell while it fades.
    wdrag_exit: std::cell::RefCell<Option<([f32; 4], [f32; 4], Instant)>>,
    wdrag_land: Option<[f32; 4]>,
    /// Reorder hint / wiggle on home icons while a widget drag reorders.
    shake: Option<widget_drag::Shake>,
    /// "Add to Home screen" request waiting on the confirm sheet.
    pin_request: Option<tang_android_bridge::events::PinRequest>,
    widget_edit: Option<WidgetEdit>,
    /// Open folder card.
    folder_open: Option<String>,
    folder_motion: Option<FolderMotion>,
    /// Live folder face bounds by folder id (grid and dock tiles).
    folder_faces: std::rc::Rc<std::cell::RefCell<HashMap<String, gpui::Bounds<gpui::Pixels>>>>,
    /// Folder faces painted last frame (taken each frame for the v2 paper shader).
    folder_faces_painted: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Bounds<gpui::Pixels>, bool)>>>,
    /// The command bar's body this frame (window dp), for the paper shader.
    cmd_rect: std::cell::Cell<Option<[f32; 4]>>,
    /// The lowdown card's bounds this frame (paper look), for the shader.
    lowdown_painted: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// The open folder's palette arcs last frame (centre x, y, radius, half thickness, mid, half span).
    palette_lobes: std::cell::RefCell<Vec<[f32; 6]>>,
    /// Home's raised tiles, kept while a folder is open over them.
    home_tiles_cache: std::cell::RefCell<(Vec<tang_core::a11y::Node>, Vec<tang_core::a11y::Node>)>,
    /// The dock's box painted last frame (the v2 glass dock).
    dock_painted: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// The open folder's name chip painted last frame (glass under the paper look).
    folder_label_painted: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    drawer_tab: DrawerTab,
    /// Folder whose name is being edited (old name kept to revert an empty one).
    folder_rename: Option<(String, String)>,
    /// The folder name is selected: the next key replaces it (Launcher3).
    folder_rename_sel: bool,
    /// Long-pressed folder's menu (id, anchor).
    folder_menu: Option<(String, gpui::Point<gpui::Pixels>)>,
    folder_confirm_remove: Option<String>,
    /// A dragged app hovering a home / dock cell: target and since when.
    folder_hover: Option<(lay::Target, Instant)>,
    /// Icon reorder alarm / live preview (see [`IconReorder`]).
    icon_reorder: Option<IconReorder>,
    /// Removal waiting behind the Undo snackbar.
    pending_removal: Option<PendingRemoval>,
    /// Drag inside / over the open folder ring.
    folder_drag: Option<FolderDrag>,
    /// Ring slide after an in-folder reorder: app → (from position, since).
    folder_slide: std::cell::RefCell<HashMap<AppId, ((f32, f32), Instant)>>,
    /// Snackbar on its way out (since), so it fades instead of popping.
    snack_out: Option<Instant>,
    removal_token: u64,
    /// App dragged out of an open folder.
    drag_from_folder: Option<String>,
    /// Grid page the lifted icon came from (a cross-page drop removes it there).
    drag_from_page: Option<usize>,
    /// Lifted icon held at a screen edge: direction (−1 / +1) and since when.
    edge_hold: Option<(i32, Instant)>,
    /// Grid pages this drag opened (only these may be pruned on drop).
    drag_new_pages: Vec<(usize, String)>,
    /// Workspace the lifted icon came from (home icons only; the dock is global).
    drag_from_ws: Option<usize>,
    /// Drag across workspaces: hold over a bar chip (pager::ChipHover).
    chip_hover: tang_core::pager::ChipHover,
    /// Drag hint capsule motion (spec R): rise, width morph, exit on drop.
    hint_m: std::cell::RefCell<Option<tang_ui::HintMotion>>,
    /// Measured hint widths keyed by (text, rem size): measured once, not per frame.
    hint_w: std::cell::RefCell<Vec<(String, f32, f32)>>,
    /// Workspace bar chips as last painted (window px), for drag hover.
    chip_bounds: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Bounds<gpui::Pixels>, usize)>>>,
    /// Notification dots: (user serial, package) → summary.
    notifs: HashMap<(u64, String), tang_android_bridge::events::AppNotifs>,
    /// Keyboard input goes to the wordmark text.
    editing_wordmark: bool,
    /// Crash-loop guard tripped: plain app list only.
    safe_mode: bool,
    settings_open: bool,
    /// Unified settings: search text; the subpage shown (`None`: top
    /// level) and the last one shown (drawn while it slides out); the row a
    /// search jumped to (flash start) and whether it was scrolled to yet.
    settings_query: TextFieldState,
    /// Safe mode's "Search apps" filter.
    safe_query: TextFieldState,
    settings_page: Option<tang_core::tang_settings::Section>,
    settings_page_last: tang_core::tang_settings::Section,
    settings_flash: Option<(&'static str, Instant)>,
    /// The keyboard just went down under settings search (Back spent on it).
    settings_kb_back: bool,
    settings_flash_scrolled: std::cell::Cell<bool>,
    settings_sub_scroll: ScrollHandle,
    shape_picker: bool,
    slider_drag: Option<(SliderKey, f32, f32)>,
    /// Last slider pan event; a pending value applies once the finger rests.
    slider_last: Instant,
    /// Start position of the slider pan in progress / already applied.
    slider_start: Option<gpui::Point<gpui::Pixels>>,
    slider_done: Option<gpui::Point<gpui::Pixels>>,
    slider_pending: Option<(SliderKey, u32)>,
    slider_track: std::rc::Rc<std::cell::RefCell<HashMap<SliderKey, (f32, f32)>>>,
    /// Stable inputs of the portrait grid from the last portrait frame
    /// (landscape shows fewer rows of the same layout); `None` until a
    /// portrait frame was laid out. Lasting layout changes take their rows
    /// from this ([`lay::PortraitGrid::rows`]), never from a frame's rows.
    portrait: Option<lay::PortraitGrid>,
    settings_scroll: ScrollHandle,
    sheet: Option<SheetTrack>,
    /// Momentum of a released sheet pan still arrives with this start position; ignore it.
    sheet_ignore: Option<gpui::Point<gpui::Pixels>>,
    drawer_scroll: ScrollHandle,
    scrub: Option<Scrub>,
    /// Rail rect (logical) as last laid out: x, top, bottom.
    rail: (f32, f32, f32),
    rail_excluded: bool,
    rail_rect: [i32; 4],
    drawer_icons_requested: bool,
    /// Per-window frame clock (tang-motion): vsync-timed dt, one frame request.
    clock: tang_motion::FrameClock,
    /// Enter/exit presences (motion-entrances), ticked by `clock`.
    fx: fx_view::Motion,
    /// Animator duration scale (0 = reduce motion), refreshed on resume.
    anim_scale: f32,
    /// Last time render re-read the animator scale while the pill was focused.
    anim_checked: Option<Instant>,
    /// ViewConfiguration min fling velocity, logical px/s.
    fling: f32,
    /// Mandatory bottom gesture inset, logical px.
    gesture_bottom: f32,
    themes: ThemeStore,
    state_writer: persist::Writer,
    cache_writer: persist::Writer,

    raw: Vec<RawApp>,
    meta: Vec<RawMeta>,
    apps: Vec<LApp>,
    by_id: HashMap<AppId, usize>,
    icons: HashMap<AppId, (IconStamp, Arc<RenderImage>)>,
    /// C14 (P6): when each real icon arrived, so it fades in over its letter face.
    icon_arrived: HashMap<AppId, Instant>,
    /// C8: drawer grid FLIP, and the cell bounds its prepaint recorded.
    drawer_flip: tang_ui::flip::Flip<AppId>,
    /// What the drawer's rows were laid out from last frame: same again = their
    /// heights still hold, and rows far off screen can be spacers.
    drawer_rows_sig: std::cell::Cell<u64>,
    /// How tall the drawer's rows are (the recent apps, a plain row, one under a
    /// letter; NaN: not seen yet), and a hash of what that depends on.
    drawer_rows_h: std::cell::Cell<(u64, [f32; 3])>,
    /// C15: home grid cells (install / remove / move).
    home_cells: tang_ui::flip::Cells<Item>,
    /// Dock slots: same FLIP as home (push-aside preview, drops, Remove, Undo).
    dock_cells: tang_ui::flip::Cells<Item>,
    /// C26: command palette rows.
    palette_flip: tang_ui::flip::Flip<u64>,
    /// A2: hidden-apps rows in settings.
    hidden_flip: tang_ui::flip::Flip<u64>,
    /// P5 text rolls: (site, key) -> rolling text.
    texts: tang_ui::flip::Texts<(u16, u64)>,
    /// C13: the thumb's last geometry, for its fade-out.
    last_thumb: std::cell::Cell<(f32, f32)>,
    /// B14: drop-target ring (from, to, since) and whether one was drawn this frame.
    ring_anim: std::cell::RefCell<Option<([f32; 4], [f32; 4], Instant)>>,
    ring_drawn: std::cell::Cell<bool>,
    /// C5: frequent card level, showing count and start (icon stagger).
    frequent_lv: std::cell::Cell<f32>,
    /// C7: last scrub letter and match count (drawn while they fade out).
    scrub_last: std::cell::Cell<char>,
    /// C27: safe-mode app rows.
    safe_flip: tang_ui::flip::Flip<AppId>,
    /// C25: palette on screen and the recolour in progress (from, to, since).
    pal_shown: Option<tang_theme::Palette>,
    pal_lerp: Option<(tang_theme::Palette, tang_theme::Palette, Instant)>,
    /// B10: resize candidate rect spring, and the last (id, rect) drawn.
    we_anim: std::cell::RefCell<Option<([f32; 4], [f32; 4], Instant)>>,
    we_last: std::cell::Cell<(i32, [f32; 4])>,
    /// C23: last (dx px, α) sent to the native widget frames.
    widget_motion_sent: Option<(f32, f32)>,
    /// Wordmark row height while it closes.
    wm_h_last: std::cell::Cell<f32>,
    match_last: std::cell::Cell<usize>,
    frequent_epoch: std::cell::Cell<u32>,
    frequent_at: std::cell::Cell<Instant>,
    /// Small in-place toggles (dots, tags, fields, dims): (site, key) -> level.
    toggles: tang_ui::flip::Toggles<(u16, u64)>,
    /// Boxed fields: key -> (error last frame, when the error last appeared).
    boxed_err: std::cell::RefCell<HashMap<u64, (bool, Option<Instant>)>>,
    /// C21: Tang widget rects (add / remove / resize).
    tang_rects: std::cell::RefCell<tang_widgets::TangRects>,
    drawer_pitch: std::rc::Rc<std::cell::Cell<[f32; 2]>>,
    /// The drawer's glass this frame (x, y, w, h, corner radius), for the paper shader.
    drawer_glass: std::rc::Rc<std::cell::RefCell<Vec<[f32; 6]>>>,
    /// Home glass (the Lowdown's chips), collected at paint like the drawer's.
    home_glass: std::rc::Rc<std::cell::RefCell<Vec<[f32; 6]>>>,
    /// How far ahead of its words moving glass is sent (it shows a frame later).
    glass_lead: std::cell::Cell<(f32, f32)>,
    /// Paper cards painted this frame (x, y, w, h, radius): raised by the renderer.
    paper_cards: std::rc::Rc<std::cell::RefCell<Vec<emboss_proto::PaperCard>>>,
    /// The app drawer's section bars, raised on its own sheet.
    drawer_bumps: std::rc::Rc<std::cell::RefCell<Vec<emboss_proto::PaperCard>>>,
    /// Raised paper pills (the feed's selected tag), trimmed to their well.
    paper_pills: std::rc::Rc<std::cell::RefCell<Vec<[f32; 6]>>>,
    /// Perf (jank-notes D1): the drawer's filtered A–Z order, keyed by a
    /// hash of everything `drawer_entries` reads, so a quiet frame skips the
    /// per-app lowercase + sort (it only re-hashes, allocation-free).
    drawer_entries_memo: std::cell::RefCell<Option<(u64, Vec<usize>)>>,
    /// Perf (jank-notes D2): grid label fit per (label, cell width, font
    /// scale) hash, so tiles don't re-measure every label each frame.
    label_memo: std::cell::RefCell<HashMap<u64, (String, Option<String>)>>,
    icon_px: u32,
    worker: IconHandle,
    /// Edit workspaces cards: icons masked in another workspace's shape,
    /// keyed (app, shape). `None` = requested, not in yet.
    card_icons: std::cell::RefCell<HashMap<(AppId, u8), Option<Arc<RenderImage>>>>,

    /// The search pill's field (home search, palette, drawer filter).
    search: TextFieldState,
    /// The query as of the last change (for the miss shake).
    search_before: String,
    /// The one focused text field (text-fields.md §7).
    focused: Option<FocusedField>,
    /// Wordmark and folder-name edit buffers (written back on change).
    wordmark_field: TextFieldState,
    folder_field: TextFieldState,
    /// Results scroller; snapped to the bottom (best hit) whenever the query changes.
    scroll: ScrollHandle,
    /// (query, available height) the scroller was last anchored for.
    scrolled_for: Option<(String, i32, usize)>,
    /// Search results held at the bottom (best hit) until the user scrolls.
    results_pinned: bool,
    keyboard: bool,
    kb_mode: KeyboardMode,
    /// Search pill motion (tang_ui::pill): moment counters.
    pill: tang_ui::PillMotion,
    /// Physical px: top, bottom, left, right, ime.
    insets: [f32; 5],
    apps_dirty: bool,
    listed_at: Option<Instant>,
    listing: bool,
    /// The last app listing failed (search pill Error state until a retry lands).
    list_error: bool,
    /// Row pressed: id, when, row centre y (logical px).
    press: Option<(AppId, Instant, f32)>,
    /// Icon motion (tang_ui::animated_icon): the tile a finger is down on, when
    /// each app was last launched / dropped / refused, when the drawer opened,
    /// and whether any icon is mid-moment (render then keeps frames coming).
    tile_down: Option<AppId>,
    icon_moments: HashMap<AppId, IconMoments>,
    /// Results motion (3.7 N) and the last non-empty hits, drawn while the card sinks.
    results_motion: tang_ui::results_motion::ResultsMotion,
    results_kept: Vec<AnyHit>,
    drawer_opened_at: Option<Instant>,
    tilt_drawn_at: Option<Instant>,
    drawer_was_open: bool,
    icons_moving: std::cell::Cell<bool>,
    /// Search results kept between frames (see `hits`).
    find: FindMemo,
    /// Recordings found for the main search's text.
    rec_found: Option<(String, Vec<usize>)>,
    /// Home as last drawn, kept while only the drawer moves over it.
    home_kept: HomeKept,
    /// Icon buttons pressed recently (`id:key` → press time): the sine-wave
    /// ripple plays on their disc for `tang_ui::menu::RIPPLE`.
    icon_btn_pressed: std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, Instant>>>,
    menu: Option<Menu>,
    last_icon_query: Option<String>,
    /// Hash of the Monet ints + dark flag the wallpaper theme was made from.
    wallpaper_key: Option<u64>,
    /// Last seen `actions::profile_state_hash()`; a change forces a relist.
    profile_hash: Option<i64>,
    /// Private Space / secondary-user state for the profile action results.
    profile_facts: ProfileFacts,
    /// Bumped per ThemeChanged; only the newest delayed re-check runs.
    theme_gen: u64,
    /// Call recordings screen (rec_view.rs).
    rec: rec_view::Rec,
    /// Weather radar page (radar_view.rs).
    radar: radar_view::RadarUi,
    models: models_view::ModelsUi,
    /// −1 feed page (feed_view.rs).
    feed: feed_view::Feed,
    /// Phase 5 theme bundles (bundle_view.rs).
    bundles: bundle_view::Bundles,
    /// Workspace shown (index into layout.workspaces); HOME → default.
    ws: usize,
    /// Horizontal page swipe in progress (pager_view.rs).
    hpan: pager_view::HPan,
    /// A second finger joined the touch (radar map): page swipes ignore it until it lifts.
    page_two_finger: bool,
    /// Page position in rendered slots (0 = shown page centred, −1 = next
    /// slot fully shown), on PAGE_SPRING (motion-polish item 1).
    page_x: Spring,
    /// When `page_x` last came to rest (momentum swallow window).
    page_settled_at: Option<Instant>,
    /// Follow-through after a committed release: (when, release px/s).
    follow: Option<(Instant, f32)>,
    /// Edge release: the shown page's indicator dot wobbles from then.
    edge_wobble: Option<Instant>,
    /// ViewConfiguration touch slop, dp (page / drawer axis lock).
    touch_slop: f32,
    welcome: Welcome,
    /// A finger is down anywhere (root mouse down/up).
    touch_down: bool,
    /// Welcome stagger index of the dock rows (set by home_view).
    welcome_dock_row: usize,
    /// Folder face bounce (welcome wiggle, folder catch), from then.
    folder_settle: HashMap<String, Instant>,
    /// This frame's motion scale, for renders without `cx`.
    welcome_k: std::cell::Cell<f32>,
    /// Home edit mode: workspaces, pages, theme picker (edit_view.rs).
    edit: edit_view::EditState,
    /// Search-first: Back hid the keyboard for the rest of this visit.
    sf_dismissed: bool,
    /// Workspace slide in progress: (+1 = incoming from the right, started).
    ws_slide: Option<(i32, Instant)>,
    /// Toggles (spec P): last seen state per key and when it flipped.
    toggle_anim: std::cell::RefCell<HashMap<String, (bool, Instant, f32)>>,
    /// Last system-bar appearance sent (light theme → dark icons).
    light_bars: Option<bool>,
    /// Picker Undo (6 s): (look key, look before, when, colours only).
    look_undo: Option<(String, tang_core::look::Look, Instant, bool)>,
    /// When the Undo row's fade-out timer was armed for (one per undo).
    look_undo_armed: std::cell::Cell<Option<Instant>>,
    /// Look key the picker's "Pick from the system" targets, and when.
    look_pick: Option<(String, Instant)>,
}

impl LauncherView {
    fn new(cx: &mut Context<Self>) -> Self {
        let t0 = Instant::now();
        let paths = Paths::new();
        let fresh_install = !paths.config.exists();
        let config = persist::load_config(&paths);
        tang_core::clock::set_24h(config.clock_24h);
        let state = persist::load_state(&paths);
        let layout = persist::load_layout(&paths, &config);
        reschedule_jobs(&layout);
        let mut guard: tang_core::guard::Guard = tang_core::config::load(&paths.guard).unwrap_or_default();
        let safe_mode = guard.on_start_after(now(), actions::last_exit_was_crash());
        let mut soak: tang_core::soak::Soak = tang_core::config::load(&paths.soak).unwrap_or_default();
        {
            let today = actions::today();
            if !today.is_empty() {
                soak.start(&today, safe_mode);
                log::info!("tang soak: start {today} fallback={safe_mode}");
                if let Err(e) = tang_core::config::save(&paths.soak, &soak) {
                    log::error!("soak.toml: {e}");
                }
            }
        }
        if safe_mode {
            log::error!("tang: crash-loop guard fallback: {} unstable starts", guard.starts.len());
        }
        if let Err(e) = tang_core::config::save(&paths.guard, &guard) {
            log::error!("guard.toml: {e}");
        }
        {
            let path = paths.guard.clone();
            cx.spawn(async move |_this, cx| {
                cx.background_executor().timer(Duration::from_secs(tang_core::guard::STABLE_AFTER)).await;
                let mut g: tang_core::guard::Guard = tang_core::config::load(&path).unwrap_or_default();
                g.on_stable();
                let _ = tang_core::config::save(&path, &g);
                log::info!("crash guard: stable");
            })
            .detach();
        }
        let kb_mode = state.keyboard.unwrap_or(config.search.default_keyboard);
        let display_wide = tang_android_bridge::theme::wide_color_gamut().unwrap_or_else(|e| {
            log::warn!("display gamut: isWideColorGamut unavailable ({e}); assuming sRGB display");
            false
        });
        let p3_wanted = config.display_gamut.wants_p3(display_wide);
        log::info!(
            "display gamut: config={:?} display_wide={display_wide} -> {}",
            config.display_gamut,
            if p3_wanted { "display-p3" } else { "srgb" }
        );
        gpui_mobile::request_display_p3(p3_wanted);
        // Optimistic: theme bytes and icons are encoded P3 from the first frame;
        // `render` drops back to sRGB if tagging the surface fails.
        tang_theme::set_output_gamut(if p3_wanted { Gamut::DisplayP3 } else { Gamut::Srgb });
        // Colours come from the active theme bundle (apply_bundle, below).
        let themes = ThemeStore::new(Some(paths.themes.clone()));
        actions::set_icon_shape(layout.home.icon_shape);
        apply_tile_shape(layout.home.icon_shape);
        let (worker, icon_rx) = IconWorker::spawn(paths.cache.clone());

        let mut this = Self {
            config_mtime: persist::mtime(&paths.config),
            paths,
            config,
            state,
            state_dirty: false,
            layout,
            layout_writer: persist::Writer::default(),
            layout_dirty: false,
            home_dims: (0, 0),
            geo: Geo::default(),
            drag: None,
            preview: None,
            preview_since: Instant::now(),
            long_press_ms: 400,
            drop_targets: vec![],
            pinned_grid: None,
            rail_ignore: None,
            rail_pending: None,
            rail_pass: None,
            suggest_rows: 0,
            tile_bounds: Default::default(),
            icon_bounds: Default::default(),
            icon_clip: Default::default(),
            icon_clip_anchor: Vec::new(),
            icon_anchor: Vec::new(),
            drawer_tiles_from: Default::default(),
            drawer_anchor_from: None,
            edit_touch_last: Default::default(),
            edit_tap_from: None,
            a11y: Default::default(),
            row_icons: Default::default(),
            row_icon_anchor: Vec::new(),
            drawer: Spring::new(0.0, 0.0, 0.0),
            home_menu: None,
            soak,
            soak_writer: persist::Writer::default(),
            lowdown: None,
            lowdown_widths: Default::default(),
            lowdown_menu: None,
            busy_peek: None,
            day_bar_at: Default::default(),
            forecast: None,
            weather_sheet: None,
            weather_details: false,
            day_sheet: false,
            lowdown_facts: None,
            lowdown_top: None,
            lowdown_cache: None,
            lowdown_signals: None,
            lowdown_reminder: None,
            lowdown_script_fallbacks: 0,
            lowdown_logged: None,
            calendars: None,
            config_import: None,
            config_picking: false,
            contacts: Default::default(),
            web: Default::default(),
            wall_sampled: None,
            wall_sample_dirty: true,
            lowdown_colour: None,
            cal_depth: 0,
            icon_style_applied: None,
            theme_stage: None,
            pack_covers: Default::default(),
            icon_picker: None,
            sheet_swipe: None,
            swallow_pan: None,
            home_pan_live: false,
            widget_menu: None,
            widget_target: None,
            widget_rects: vec![],
            widget_sent: vec![],
            widgets_shown: None,
            widget_picker: None,
            widget_picker_scroll: ScrollHandle::new(),
            ws_tabs_scroll: ScrollHandle::new(),
            widget_picker_pkg: None,
            widget_previews: HashMap::new(),
            bar_hover: std::cell::Cell::new(None),
            wall_offsets: None,
            pick_thumbs: Default::default(),
            pending_widget: None,
            widgets_reconciled: false,
            wdrag: None,
            wdrag_cell_anim: Default::default(),
            wdrag_exit: Default::default(),
            wdrag_land: None,
            shake: None,
            pin_request: None,
            widget_edit: None,
            folder_open: None,
            drawer_tab: DrawerTab::default(),
            folder_motion: None,
            folder_faces: Default::default(),
            folder_faces_painted: Default::default(),
            home_tiles_cache: Default::default(),
            palette_lobes: Default::default(),
            lowdown_painted: Default::default(),
            cmd_rect: Default::default(),
            dock_painted: Default::default(),
            folder_label_painted: Default::default(),
            folder_rename: None,
            folder_rename_sel: false,
            folder_menu: None,
            folder_confirm_remove: None,
            folder_hover: None,
            icon_reorder: None,
            pending_removal: None,
            folder_drag: None,
            folder_slide: Default::default(),
            snack_out: None,
            removal_token: 0,
            drag_from_folder: None,
            drag_from_page: None,
            edge_hold: None,
            drag_new_pages: vec![],
            drag_from_ws: None,
            chip_hover: Default::default(),
            hint_m: Default::default(),
            hint_w: Default::default(),
            chip_bounds: Default::default(),
            notifs: HashMap::new(),
            editing_wordmark: false,
            safe_mode,
            settings_open: false,
            settings_query: text_input::single("", text_input::cap::SEARCH),
            safe_query: text_input::single("", text_input::cap::SEARCH),
            settings_page: None,
            settings_page_last: tang_core::tang_settings::Section::Home,
            settings_flash: None,
            settings_kb_back: false,
            settings_flash_scrolled: std::cell::Cell::new(true),
            settings_sub_scroll: ScrollHandle::new(),
            shape_picker: false,
            slider_drag: None,
            slider_last: Instant::now(),
            slider_start: None,
            slider_done: None,
            slider_pending: None,
            slider_track: Default::default(),
            portrait: None,
            settings_scroll: ScrollHandle::new(),
            sheet: None,
            sheet_ignore: None,
            drawer_scroll: ScrollHandle::new(),
            scrub: None,
            rail: (0.0, 0.0, 0.0),
            rail_excluded: false,
            rail_rect: [0; 4],
            drawer_icons_requested: false,
            clock: tang_motion::FrameClock::new(),
            fx: fx_view::Motion::new(),
            anim_scale: actions::animator_scale(),
            anim_checked: None,
            fling: 0.0,
            gesture_bottom: 0.0,
            themes,
            state_writer: persist::Writer::default(),
            cache_writer: persist::Writer::default(),
            raw: vec![],
            meta: vec![],
            apps: vec![],
            by_id: HashMap::new(),
            icons: HashMap::new(),
            icon_arrived: HashMap::new(),
            drawer_rows_sig: Default::default(),
            drawer_rows_h: std::cell::Cell::new((0, [f32::NAN; 3])),
            drawer_flip: tang_ui::flip::Flip::new(tang_ui::flip::Layout::Slots, true).with_stagger(tang_motion::Stagger::new(24, 2)),
            drawer_pitch: Default::default(),
            drawer_glass: Default::default(),
            home_glass: Default::default(),
            glass_lead: Default::default(),
            paper_cards: Default::default(),
            drawer_bumps: Default::default(),
            paper_pills: Default::default(),
            drawer_entries_memo: Default::default(),
            label_memo: Default::default(),
            home_cells: Default::default(),
            dock_cells: Default::default(),
            palette_flip: tang_ui::flip::Flip::new(tang_ui::flip::Layout::Slots, false),
            toggles: Default::default(),
            boxed_err: Default::default(),
            hidden_flip: tang_ui::flip::Flip::new(tang_ui::flip::Layout::Slots, false),
            texts: Default::default(),
            last_thumb: Default::default(),
            ring_anim: Default::default(),
            ring_drawn: Default::default(),
            frequent_lv: Default::default(),
            scrub_last: std::cell::Cell::new(' '),
            safe_flip: tang_ui::flip::Flip::new(tang_ui::flip::Layout::Slots, false),
            pal_shown: None,
            pal_lerp: None,
            we_anim: Default::default(),
            we_last: std::cell::Cell::new((0, [0.0; 4])),
            widget_motion_sent: None,
            wm_h_last: Default::default(),
            match_last: Default::default(),
            frequent_epoch: Default::default(),
            frequent_at: std::cell::Cell::new(Instant::now()),
            tang_rects: Default::default(),
            icon_px: 0,
            card_icons: Default::default(),
            worker,
            search: text_input::single("", text_input::cap::SEARCH),
            search_before: String::new(),
            focused: None,
            wordmark_field: text_input::single("", text_input::cap::WORDMARK),
            folder_field: text_input::single("", text_input::cap::FOLDER),
            scroll: ScrollHandle::new(),
            scrolled_for: None,
            results_pinned: true,
            keyboard: false,
            kb_mode,
            pill: tang_ui::PillMotion::default(),
            insets: *events::INSETS.lock().unwrap(),
            apps_dirty: true,
            listed_at: None,
            listing: false,
            list_error: false,
            press: None,
            tile_down: None,
            icon_moments: HashMap::new(),
            results_motion: Default::default(),
            results_kept: Vec::new(),
            drawer_opened_at: None,
            tilt_drawn_at: None,
            drawer_was_open: false,
            icons_moving: std::cell::Cell::new(false),
            home_kept: Default::default(),
            find: Default::default(),
            rec_found: None,
            icon_btn_pressed: Default::default(),
            menu: None,
            last_icon_query: None,
            wallpaper_key: None,
            profile_hash: None,
            profile_facts: ProfileFacts::default(),
            theme_gen: 0,
            rec: Default::default(),
            radar: Default::default(),
            models: Default::default(),
            feed: Default::default(),
            bundles: Default::default(),
            ws: 0,
            hpan: Default::default(),
            page_two_finger: false,
            page_x: Spring::with(tang_ui::icon::motion::PAGE_SPRING, 0.0, 0.0, 0.0),
            page_settled_at: None,
            follow: None,
            edge_wobble: None,
            touch_slop: TOUCH_SLOP,
            welcome: Welcome::default(),
            touch_down: false,
            welcome_dock_row: 1,
            folder_settle: HashMap::new(),
            welcome_k: std::cell::Cell::new(1.0),
            edit: Default::default(),
            sf_dismissed: false,
            ws_slide: None,
            toggle_anim: Default::default(),
            light_bars: None,
            look_undo: None,
            look_undo_armed: Default::default(),
            look_pick: None,
        };
        this.ws = this.layout.default_workspace();
        popup::ANIM_SCALE.store(this.anim_scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
        sync_reduce_motion(this.anim_scale, cx);
        actions::set_allow_rotation(this.layout.home.allow_rotation);
        tang_ui::set_font_scale(actions::font_scale());
        this.bundles = bundle_view::Bundles::load(&this.paths.themes, &this.paths.cache);
        this.migrate_icon_style();
        this.migrate_looks();
        if fresh_install {
            this.first_run_look();
        }
        this.sync_look_shape();
        this.migrate_tang_widgets();
        this.apply_bundle();

        // Instant first frame from the last good listing.
        if let Some(cache) = AppsCache::load(&this.paths.apps_cache) {
            log::info!("apps.cache: {} apps, {} meta", cache.apps.len(), cache.meta.len());
            this.raw = cache.apps;
            this.meta = cache.meta;
            this.rebuild(false);
        }
        log::info!("launcher view ready in {:?}", t0.elapsed());

        // Loop A: bridge events (drained and merged).
        let rx = events::receiver();
        cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let mut evs = vec![first];
                while let Ok(e) = rx.try_recv() {
                    evs.push(e);
                }
                let apps_changed = evs.contains(&BridgeEvent::AppsChanged);
                if apps_changed {
                    // Debounce bursts (install = removed + added + changed).
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                    while let Ok(e) = rx.try_recv() {
                        evs.push(e);
                    }
                }
                let ok = this.update(cx, |v, cx| {
                    let mut seen_apps = false;
                    for e in evs {
                        if e == BridgeEvent::AppsChanged {
                            if seen_apps {
                                continue;
                            }
                            seen_apps = true;
                        }
                        v.on_event(e, cx);
                    }
                    cx.notify();
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        // Loop B: decoded icons → GPU images.
        cx.spawn(async move |this, cx| {
            while let Ok((id, icon)) = icon_rx.recv().await {
                let mut batch = vec![(id, icon)];
                while let Ok(more) = icon_rx.try_recv() {
                    batch.push(more);
                }
                let ok = this.update(cx, |v, cx| {
                    for (id, icon) in batch {
                        let stamp = icon.stamp;
                        // Drop a late result for an icon that has since changed.
                        let current = v.by_id.get(&id).map(|&i| (v.raw[i].updated_ms, v.raw[i].flags));
                        if current.is_some_and(|c| c != stamp) {
                            continue;
                        }
                        if let Some(shape) = icon.shape {
                            if let Some(img) = to_render_image(icon) {
                                v.card_icons.borrow_mut().insert((id, shape), Some(img));
                            }
                            continue;
                        }
                        if let Some(img) = to_render_image(icon) {
                            match v.theme_stage.as_mut() {
                                Some(st) => {
                                    st.wait.remove(&id);
                                    st.icons.insert(id, (stamp, img));
                                }
                                None => {
                                    // C14: a first arrival fades in over the letter face;
                                    // a refresh of an icon already drawn swaps in place.
                                    if !v.icons.contains_key(&id) {
                                        v.icon_arrived.insert(id.clone(), Instant::now());
                                    }
                                    v.icons.insert(id, (stamp, img));
                                    v.home_kept.stale = true;
                                }
                            }
                        }
                    }
                    if v.commit_theme_stage(false) {
                        v.save_if_dirty(cx);
                    }
                    cx.notify();
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        this.relist(cx);
        this
    }

    /// App tiles (home, dock, drawer) as TalkBack nodes: label plus profile
    /// suffix, never the letter of a letter tile.
    /// Tile nodes as (under, over): under sit beneath every marked control;
    /// while a folder is open (no popup over it) its own tiles, painted
    /// last, go over its cover and the home tiles behind it are dropped.
    fn a11y_tiles(&self) -> (Vec<tang_core::a11y::Node>, Vec<tang_core::a11y::Node>) {
        use tang_core::a11y::{self as ax, flag, Node, Role};
        let node = |(i, (b, id)): (usize, &(gpui::Bounds<gpui::Pixels>, AppId))| {
            let a = &self.apps[*self.by_id.get(id)?];
            let b = self.icon_clip_anchor.get(i).unwrap_or(b);
            let rect: [f32; 4] = [b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into()];
            // Scrolled out of its list (clipped to nothing): not reachable.
            if rect[2] < 1.0 || rect[3] < 1.0 {
                return None;
            }
            Some(Node::new(format!("tile/{}", id.0), rect, Role::Image, ax::app(&a.label, a.work, a.private, a.paused), flag::CLICKABLE | flag::LONG_CLICKABLE))
        };
        let folder = self.folder_open.as_ref().and_then(|f| self.layout.folder(f));
        match folder {
            // Overlays painted after the folder card bring their own cover; the
            // folder tiles must not float above it, so they publish nothing then.
            Some(f)
                if self.menu.is_none()
                    && self.folder_menu.is_none()
                    && self.folder_confirm_remove.is_none()
                    && self.widget_edit.is_none()
                    && !self.settings_open
                    && !self.rec.open
                    && self.edit.screen.is_none()
                    && !self.shape_picker
                    && self.drag.is_none()
                    && self.preview.is_none() =>
            {
                // Folder tiles are painted after the home ones: take the trailing run.
                let n = self.icon_anchor.iter().rev().take_while(|(_, id)| f.apps.contains(id)).count();
                let start = self.icon_anchor.len() - n;
                (Vec::new(), self.icon_anchor.iter().enumerate().skip(start).filter_map(node).collect())
            }
            // Settled open drawer: only its own tiles, above its cover.
            _ => match self.drawer_anchor_from.filter(|&i| i <= self.icon_anchor.len() && self.drawer_open()) {
                Some(i) => (Vec::new(), self.icon_anchor.iter().enumerate().skip(i).filter_map(node).collect()),
                None => (self.icon_anchor.iter().enumerate().filter_map(node).collect(), Vec::new()),
            },
        }
    }

    fn on_event(&mut self, e: BridgeEvent, cx: &mut Context<Self>) {
        // Whatever Android just said may show on home (a badge, the lowdown, an app, the theme).
        if !matches!(e, BridgeEvent::Tilt) { self.home_kept.stale = true; }
        match e {
            BridgeEvent::AppsChanged => {
                self.apps_dirty = true;
                // Kept result rows hold app indices; a relist would point them at other apps.
                self.results_kept.clear();
                // Rows may move; the menu is anchored to a row's y.
                self.menu = None;
                self.relist(cx);
            }
            BridgeEvent::Home => {
                // HOME press contract (tang_core::shell): overlays, query,
                // default workspace, keyboard — in that order.
                let mut shell = Shell {
                    popup_open: self.menu.is_some(),
                    drawer_open: self.drawer_open(),
                    query: { let q = self.search.text().to_string(); self.search.set_text(""); q },
                    keyboard_shown: self.keyboard,
                    search_first_dismissed: self.sf_dismissed,
                    ..Default::default()
                };
                let fx = shell.on_home(self.layout.default_workspace(), self.config.search_on_home);
                // A lifted widget is cancelled first (ghost fades, icons slide
                // back), then HOME goes home as usual.
                if self.wdrag.is_some() {
                    self.widget_drag_end(None, cx);
                }
                // Phase 5: HOME returns to the default workspace (its ⌂ page).
                let def = self.layout.default_workspace();
                self.switch_workspace(def);
                self.menu = None;
                self.drag_abort();
                self.drag_from_ws = None;
                self.drag_from_page = None;
                // HOME lands on the workspace's home page: one slot away it
                // settles there on PAGE (cancelling a pan), else a snap.
                self.page_reset();
                let ws = self.current_ws();
                let home_id = self.layout.workspaces.get(ws).and_then(|w| w.pages.get(w.home_page as usize)).map(|p| p.id.clone());
                if let Some(id) = home_id {
                    self.go_page_animated(&id);
                }
                self.layout.current_page = None;
                self.home_menu = None;
                self.widget_menu = None;
                self.widget_edit = None;
                self.finish_folder_rename();
                // HOME closes a folder at once (no catch): the page may jump.
                self.folder_open = None;
                self.folder_motion = None;
                self.folder_menu = None;
                self.folder_confirm_remove = None;
                self.widget_picker = None;
                self.icon_picker = None;
                // Everything Back closes one at a time, HOME closes at once.
                self.lowdown_menu = None;
                self.day_sheet = false;
                self.weather_details = false;
                self.config_import = None;
                self.web.consent = false;
                // motion: static (both exit via fx)
                if self.weather_sheet.take().is_some() | self.calendars.take().is_some() {
                    self.blur_field();
                }
                if self.radar_sheet_open() {
                    self.radar_keys_close(cx);
                }
                self.shape_picker = false;
                self.editing_wordmark = false;
                self.settings_open = false;
                self.edit = Default::default();
                self.rec_close();
                self.shape_picker = false;
                if fx.closed_overlays {
                    self.close_drawer();
                }
                self.search.set_text(&shell.query);
                match fx.keyboard {
                    Some(true) => self.show_keyboard(),
                    Some(false) => self.blur_field(),
                    None => {}
                }
            }
            BridgeEvent::Back => {
                if self.wdrag.is_some() {
                    self.widget_drag_end(None, cx);
                } else if self.edit_back() {
                } else if self.close_menu() {
                } else if self.icon_picker.take().is_some() {
                } else if std::mem::take(&mut self.web.consent) {
                } else if self.config_import.take().is_some() {
                } else if self.cal_back() {
                } else if self.weather_sheet.take().is_some() {
                    self.blur_field();
                } else if std::mem::take(&mut self.weather_details) {
                } else if std::mem::take(&mut self.day_sheet) {
                } else if self.lowdown_menu.take().is_some() {
                } else if self.radar_sheet_open() {
                    self.radar_keys_close(cx);
                } else if self.rec_back() {
                } else if self.feed_back() {
                } else if self.folder_rename.is_some() {
                    self.finish_folder_rename();
                } else if self.folder_confirm_remove.take().is_some() {
                } else if self.folder_menu.take().is_some() {
                    self.drag_abort();
                } else if self.folder_open.is_some() {
                    self.close_folder();
                // motion: static (exits via fx.widget_edit: B10)
                } else if self.widget_edit.take().is_some() {
                } else if self.pin_request.is_some() {
                    self.answer_pin(false, cx);
                } else if self.widget_picker.take().is_some() {
                } else if self.shape_picker {
                    self.shape_picker = false;
                } else if self.settings_open && self.settings_back() {
                } else if self.settings_open {
                    self.settings_open = false;
                } else if self.editing_wordmark {
                    self.finish_wordmark_edit();
                } else if self.widget_menu.take().is_some() || self.home_menu.take().is_some() {
                } else if self.drawer_open() {
                    if !self.search.text().is_empty() {
                        self.search.set_text("");
                    } else {
                        self.close_drawer();
                        self.blur_field();
                    }
                } else if !self.search.text().is_empty() {
                    self.search.set_text("");
                } else if let Some(id) = self.back_to_home_page() {
                    // Back on another page (Feed, Recordings…) slides home.
                    self.go_page_animated(&id);
                } else if self.keyboard {
                    // Search-first: Back hides it for the rest of this visit.
                    let mut sh = Shell { keyboard_shown: true, ..Default::default() };
                    sh.on_back_keyboard(self.config.search_on_home);
                    self.sf_dismissed = sh.search_first_dismissed;
                    self.blur_field();
                }
            }
            BridgeEvent::WidgetReady(id, ok) => {
                // Only the pending id resolves it; a stray yes is freed.
                if self.pending_widget.as_ref().is_some_and(|p| p.id != id) {
                    if ok {
                        tang_android_bridge::widgets::remove(id);
                    }
                }
                // motion: exits via fx.wdrag_pending (placeholder); icons slide back via the home cells FLIP
                else if let Some(pw) = self.pending_widget.take() {
                    match (ok, &pw.undo) {
                        (true, Some(_)) => {
                            log::info!("widget {id} added where it was dropped: {}", pw.provider);
                            self.save_layout(cx);
                        }
                        (true, None) => {
                            log::info!("widget {id} added: {}", pw.provider);
                            if self.place_new_widget(id, pw.provider, pw.sp) {
                                self.save_layout(cx);
                            } else {
                                tang_android_bridge::widgets::remove(id);
                            }
                        }
                        (false, Some(undo)) => {
                            log::info!("widget {id}: not added, drop undone");
                            self.undo_widget_drop(&pw, undo);
                            self.save_layout(cx);
                        }
                        (false, None) => log::info!("widget {id}: not added"),
                    }
                }
            }
            BridgeEvent::NotificationsChanged => {
                let list = tang_android_bridge::events::NOTIFICATIONS.lock().unwrap().clone();
                self.notifs = list.into_iter().map(|n| ((n.serial, n.package.clone()), n)).collect();
            }
            BridgeEvent::PinRequested => {
                if let Some(r) = tang_android_bridge::events::PIN_REQUEST.lock().unwrap().take() {
                    log::info!("pin request: {r:?}");
                    self.menu = None;
                    self.close_drawer();
                    self.pin_request = Some(r);
                }
            }
            BridgeEvent::WidgetLongPress(id) if self.layout.widgets.iter().any(|w| w.id == id && w.at.is_some()) => {
                self.buzz(actions::Haptic::LongPress);
                self.widget_edit = Some(WidgetEdit { id, pan: None, cand: None, done: None, last: Instant::now() });
            }
            BridgeEvent::WidgetLongPress(id) => {
                if let Some((_, r)) = self.widget_rects.iter().find(|(w, _)| *w == id) {
                    self.buzz(actions::Haptic::LongPress);
                    self.widget_menu = Some(gpui::point(px(r[0] + r[2] / 2.0), px(r[1] + r[3] / 2.0)));
                    self.widget_target = Some(id);
                }
            }
            BridgeEvent::ThemeChanged => {
                self.wall_sample_dirty = true;
                // Every configuration change lands here (fontScale is in the
                // manifest's configChanges, so the activity is not recreated):
                // re-read the system font size; rem follows it on the next frame.
                let fs = actions::font_scale();
                if (fs - tang_ui::font_scale()).abs() > f32::EPSILON {
                    tang_ui::set_font_scale(fs);
                    log::info!("font scale -> {fs}");
                    cx.notify();
                }
                self.finish_theme_imports();
                self.finish_calendar_imports(cx);
                self.check_external_wallpaper(cx);
                self.refresh_wallpaper();
                // Retry the paper's wallpaper each return home: access may have come
                // back (a reinstall resets "All files access"); a no-op once loaded.
                if emboss_proto::on() { emboss_proto::reload(); }
                self.theme_gen += 1;
                let gen = self.theme_gen;
                // The Monet overlay can be applied a moment after the colours
                // callback; check once more shortly after (one-shot, not a poll).
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(1500)).await;
                    let _ = this.update(cx, |v, cx| {
                        if v.theme_gen == gen {
                            v.check_external_wallpaper(cx);
                            if v.refresh_wallpaper() {
                                cx.notify();
                            }
                        }
                    });
                })
                .detach();
            }
            BridgeEvent::LowdownChanged => self.refresh_lowdown(),
            // Tilt only moves the glare. Over a folder or the drawer a forced
            // redraw re-runs the glass blur, so there it asks for at most ~12
            // a second; frames already drawing (springs, scrolls) read the
            // latest tilt anyway.
            BridgeEvent::Tilt => if emboss_proto::on() {
                let heavy = self.folder_open.is_some() || self.drawer_open();
                let now = Instant::now();
                if self.drawer_open() { /* the drawer hides the paper, and re-rendering its list costs more than a frame: frames it draws anyway still read the tilt */ } else if !heavy || self.tilt_drawn_at.map_or(true, |t| now - t >= Duration::from_millis(80)) {
                    self.tilt_drawn_at = Some(now);
                    cx.notify()
                }
            },
            BridgeEvent::A11yChanged => cx.notify(),
            BridgeEvent::Resumed => {
                self.finish_calendar_imports(cx);
                self.wall_sample_dirty = true;
                // Soak: was Tang still the default home when the user came back?
                let is_default = actions::is_default_home();
                self.soak_note(if is_default { "home-check default" } else { "home-check NOT-DEFAULT" }, |s, d| s.home_check(d, is_default), cx);
                // The activity may not have existed at startup: apply each resume.
                actions::set_allow_rotation(self.layout.home.allow_rotation);
                tang_android_bridge::lowdown::watch(self.layout.home.lowdown);
                // The facts read is ~10 ms of JNI: let the return-to-home frames
                // go first, then refresh (the last lowdown shows meanwhile).
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(450)).await;
                    let _ = this.update(cx, |v, cx| {
                        if v.layout.home.lowdown {
                            tang_android_bridge::lowdown::request_calendar();
                        }
                        v.refresh_lowdown();
                        cx.notify();
                    });
                })
                .detach();
                self.anim_scale = actions::animator_scale();
                popup::ANIM_SCALE.store(self.anim_scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
                sync_reduce_motion(self.anim_scale, cx);
                // Font size may have changed in Settings while we were away.
                tang_ui::set_font_scale(actions::font_scale());
                self.reload_config_if_changed();
                self.check_external_wallpaper(cx);
                self.refresh_wallpaper();
                // Welcome back arms before Search-first (its keyboard is allowed).
                self.arm_welcome(cx);
                // A new visit: Search-first opens the keyboard + Frequent row again.
                let mut sh = Shell { keyboard_shown: self.keyboard, search_first_dismissed: self.sf_dismissed, ..Default::default() };
                if sh.on_resume(self.config.search_on_home) == Some(true) && self.search.text().is_empty() && !self.drawer_open() {
                    self.show_keyboard();
                }
                self.sf_dismissed = sh.search_first_dismissed;
                self.recordings_prepare(cx);
                self.weather_on_view();
                self.finish_theme_imports();
                match self.themes.reload_if_changed() {
                    Ok(true) => log::info!("theme reloaded"),
                    Err(e) => log::error!("theme: {e}"),
                    Ok(false) => {}
                }

                // A stopped profile or a permission change sends no broadcast we
                // can receive: compare profile + permission state, relist on change.
                // permStateHash is one binder call per package: hash off the UI thread.
                let task = cx.background_executor().spawn(async {
                    actions::profile_state_hash().map(|h| h ^ actions::perm_state_hash().unwrap_or(0).rotate_left(17))
                });
                cx.spawn(async move |this, cx| {
                    let h = task.await;
                    let _ = this.update(cx, |v, cx| {
                        if let Some(h) = h {
                            if v.profile_hash.replace(h).is_some_and(|old| old != h) {
                                log::info!("profile state changed; relisting");
                                v.apps_dirty = true;
                            }
                        }
                        let stale = v.listed_at.is_none_or(|t| t.elapsed() > STALE_LIST);
                        if v.apps_dirty || stale {
                            v.relist(cx);
                        }
                    });
                })
                .detach();
            }
            BridgeEvent::Paused => {
                tang_android_bridge::lowdown::watch(false);
                self.lowdown_menu = None;
                self.menu = None;
                // Private call audio must not keep playing behind the lock
                // screen or another app.
                self.rec_pause_for_background();
                // A gesture cut off by lock / app switch never gets its end
                // event; drop its state so the first tap after resume works
                // (a live reorder preview goes back first).
                self.drag_abort();
                self.preview = None;
                self.press = None;
                self.home_menu = None;
                self.scrub = None;
                self.drop_targets.clear();
                if self.sheet.take().is_some() {
                    let pos = self.drawer.pos;
                    self.drawer = Spring::new(pos, 0.0, if pos > 0.5 { 1.0 } else { 0.0 });
                }
                self.sheet_ignore = None;
                self.rail_ignore = None;
                self.rail_pending = None;
                self.rail_pass = None;
                self.pinned_grid = None;
                // No stuck pan can freeze the page tick; the page lands.
                self.page_snap();
                // A welcome in progress ends; a fresh launch's pose stays.
                if self.welcome.at.take().is_some() {
                    self.welcome.posed = false;
                }
                self.touch_down = false;
                // A closing folder is dropped; an open one lands open.
                if self.folder_motion.as_ref().is_some_and(|m| m.closing) {
                    self.folder_motion = None;
                } else if let Some(m) = &mut self.folder_motion {
                    m.p = Spring::with(tang_ui::icon::motion::PAGE_SPRING, 1.0, 0.0, 1.0);
                    m.scrim = Spring::with(tang_ui::icon::motion::FADE_SPRING, 1.0, 0.0, 1.0);
                }
                if self.state_dirty {
                    self.save_state(cx);
                }
            }
            BridgeEvent::Insets(v) => {
                // The IME consumed Back and hid itself (we never see that
                // Back): follow it, and under Search-first that is the
                // visit's dismissal.
                let was_up = self.insets[4] > 0.0;
                self.insets = v;
                if !was_up && v[4] > 0.0 {
                    self.settings_kb_back = false;
                }
                // The keyboard's Back ended settings search editing.
                if was_up && v[4] <= 0.0 && self.settings_open && self.focused == Some(FocusedField::SettingsSearch) {
                    self.settings_kb_back = true;
                }
                if was_up && v[4] <= 0.0 && self.editing_wordmark {
                    self.finish_wordmark_edit();
                }
                if was_up && v[4] <= 0.0 && self.keyboard && !self.editing_wordmark && self.edit.renaming.is_none() && self.folder_rename.is_none() {
                    self.keyboard = false;
                    if self.config.search_on_home && self.search.text().is_empty() {
                        self.sf_dismissed = true;
                    }
                }
            }
            BridgeEvent::Recordings(k) => self.rec_event(k, cx),
            BridgeEvent::Recreated => {
                actions::set_allow_rotation(self.layout.home.allow_rotation);
                log::info!("activity recreated; GPUI app survived");
                self.insets = *events::INSETS.lock().unwrap();
                self.check_external_wallpaper(cx);
                self.refresh_wallpaper();
            }
        }
    }

    fn reload_config_if_changed(&mut self) {
        let m = persist::mtime(&self.paths.config);
        if m == self.config_mtime {
            return;
        }
        self.config_mtime = m;
        match Config::load(&self.paths.config) {
            Ok(c) => {
                log::info!("config.toml reloaded");
                // Legacy keys still steer the default look when hand-edited.
                // motion: static (a value, not a mount)
                let preset = (c.theme != self.config.theme).then(|| c.theme.clone());
                let tuning = c.palette_mode != self.config.palette_mode || c.palette != self.config.palette;
                if preset.is_some() || tuning {
                    self.wallpaper_key = None;
                }
                self.config = c;
                self.find_changed();
                tang_core::clock::set_24h(self.config.clock_24h);
                // Search may have gone inert: close the keyboard, drop focus.
                if !self.pill_state().accepts_input() {
                    self.blur_field();
                    self.pill.focused = false;
                }
                if let Some(id) = preset {
                    self.set_default_bundle(&id);
                }
                if tuning && self.look_at(tang_core::look::DEFAULT_LOOK).colors.is_wallpaper() {
                    let (mode, pc) = (self.config.palette_mode, self.config.palette);
                    self.edit_look(tang_core::look::DEFAULT_LOOK, |l| {
                        l.colors = tang_core::look::ColorSrc::Wallpaper { mode, vibrance: pc.vibrance, hue_shift: pc.hue_shift }
                    });
                }
                // Bundles: colours of the bundle in effect (or the wallpaper's).
                self.apply_bundle();
                self.rebuild(true);
            }
            Err(e) => log::error!("config.toml: {e} — keeping previous config"),
        }
    }

    /// If `theme = "wallpaper"`, read the system Monet palettes and night mode
    /// and regenerate the theme when they changed. Writes the result to
    /// `themes/wallpaper/colors.toml` for inspection. Returns true if the
    /// active theme changed.
    fn refresh_wallpaper(&mut self) -> bool {
        if !self.bundle_is_wallpaper() {
            self.wallpaper_key = None;
            return false;
        }
        let argb = match tang_android_bridge::theme::monet_argb() {
            Ok(v) => v,
            Err(e) => return self.wallpaper_fallback(&e),
        };
        let Some(monet) = tang_palette::MonetPalettes::from_argb(&argb) else {
            return self.wallpaper_fallback(&format!("expected {} colours, got {}", tang_palette::MONET_LEN, argb.len()));
        };
        let system_dark = tang_android_bridge::theme::night_mode().unwrap_or_else(|e| {
            log::error!("nightMode: {e}");
            true
        });
        let wallpaper_dark = tang_android_bridge::theme::wallpaper_dark().unwrap_or_else(|e| {
            log::error!("wallpaperDark: {e}");
            None
        });
        let (palette_mode, pc) = self.look_tuning();
        let dark = palette_mode.is_dark(system_dark, wallpaper_dark);
        let [p1, p2, p3] = tang_android_bridge::theme::wallpaper_seeds().unwrap_or_else(|e| {
            log::error!("wallpaperSeeds: {e}");
            [None; 3]
        });
        let seed = p1;
        let seeds = tang_palette::WallpaperSeeds { primary: p1, secondary: p2, tertiary: p3 };
        let opts = tang_palette::Options {
            vibrance: match pc.vibrance {
                tang_core::PaletteVibrance::Auto => tang_palette::Vibrance::Auto,
                tang_core::PaletteVibrance::Fixed(v) => tang_palette::Vibrance::Fixed(v),
            },
            hue_shift: pc.hue_shift,
            // Palette chroma follows the surface gamut. Theme colours stay Oklch
            // and are encoded once by `to_rgb_in(output_gamut())`, so a P3
            // palette is never converted twice.
            gamut: tang_theme::output_gamut(),
        };
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            argb.hash(&mut h);
            dark.hash(&mut h);
            [p1, p2, p3].hash(&mut h);
            format!("{pc:?}").hash(&mut h);
            (opts.gamut == Gamut::DisplayP3).hash(&mut h);
            h.finish()
        };
        if self.wallpaper_key == Some(key) {
            return false;
        }
        self.wallpaper_key = Some(key);
        let mode = if dark { tang_theme::Mode::Dark } else { tang_theme::Mode::Light };
        let t0 = Instant::now();
        let report = tang_palette::generate_report_seeds(&monet, mode, &opts, &seeds);
        let theme = tang_theme::Theme { name: tang_core::WALLPAPER_THEME.into(), palette: report.palette };
        log::info!(
            "wallpaper palette generated in {:?}: mode={mode:?} (system dark={system_dark}, wallpaper dark={wallpaper_dark:?}, palette_mode={:?}) key={key:016x} \
             seeds={:?} seed={} vibrance={:.2} ({:?}) hue_shift={} gamut={:?} \
             accent1_500=#{:06x} neutral1_900=#{:06x} -> bg={} surface={} text={} text_dim={} accent={} highlight={} ({} contrast fixes)",
            t0.elapsed(),
            palette_mode,
            [p1, p2, p3].map(|c| c.map(|s| format!("#{s:06x}"))),
            seed.map_or_else(|| "none".to_string(), |s| format!("#{s:06x}")),
            report.vibrance,
            pc.vibrance,
            pc.hue_shift,
            opts.gamut,
            monet.accent1.0[7] & 0xffffff,
            monet.neutral1.0[11] & 0xffffff,
            theme.bg(),
            theme.surface(),
            theme.text(),
            theme.text_dim(),
            theme.accent(),
            theme.highlight(),
            report.adjustments.len(),
        );
        let toml = tang_palette::to_toml(&theme.palette);
        let dir = self.paths.themes.join(tang_core::WALLPAPER_THEME);
        let write = std::fs::create_dir_all(&dir).and_then(|_| {
            let tmp = dir.join("colors.toml.tmp");
            std::fs::write(&tmp, toml.as_bytes())?;
            std::fs::rename(&tmp, dir.join("colors.toml"))
        });
        if let Err(e) = write {
            log::error!("write themes/wallpaper/colors.toml: {e}");
        }
        self.bundles.wallpaper_theme = Some(theme.clone());
        self.bundles.wallpaper_tuning = Some(format!("{:?}", (palette_mode, pc)));
        self.themes.set_generated(theme);
        true
    }

    fn wallpaper_fallback(&mut self, why: &str) -> bool {
        self.wallpaper_key = None;
        if self.themes.active().name == tang_core::FALLBACK_THEME {
            // Already showing the fallback: don't spam logcat on every resume.
            log::debug!("wallpaper theme unavailable ({why}); fallback already active");
            return false;
        }
        log::error!("wallpaper theme unavailable ({why}); using {}", tang_core::FALLBACK_THEME);
        match self.themes.set(tang_core::FALLBACK_THEME) {
            Ok(_) => true,
            Err(e) => {
                log::error!("fallback theme: {e}");
                false
            }
        }
    }

    /// Re-list apps and metadata on the background pool.
    fn relist(&mut self, cx: &mut Context<Self>) {
        if self.listing {
            self.apps_dirty = true;
            return;
        }
        self.listing = true;
        self.apps_dirty = false;
        let task = cx.background_executor().spawn(async {
            let t = Instant::now();
            let apps = bridge_apps::list_apps();
            let t_apps = t.elapsed();
            let meta = bridge_apps::metadata();
            log::info!("listing took {:?} (apps) + {:?} (metadata)", t_apps, t.elapsed() - t_apps);
            let facts = ProfileFacts { private: actions::private_space_state(), secondary_user: actions::is_secondary_user() };
            (apps, meta, facts)
        });
        cx.spawn(async move |this, cx| {
            let (apps, meta, facts) = task.await;
            let _ = this.update(cx, |v, cx| {
                v.listing = false;
                v.profile_facts = facts;
                v.find_changed();
                match apps {
                    Ok(apps) => {
                        v.list_error = false;
                        v.raw = apps;
                        match meta {
                            Ok(m) => v.meta = m,
                            Err(e) => log::error!("metadata: {e}"),
                        }
                        v.listed_at = Some(Instant::now());
                        v.rebuild(true);
                        let cache = AppsCache { apps: v.raw.clone(), meta: v.meta.clone() };
                        let path = v.paths.apps_cache.clone();
                        let (w, gen) = (v.cache_writer.clone(), v.cache_writer.ticket());
                        cx.background_executor().spawn(async move { w.write(gen, "apps.cache", || cache.save(&path)) }).detach();
                    }
                    Err(e) => {
                        log::error!("listApps: {e}");
                        if !v.list_error && v.raw.is_empty() {
                            // Entering Error: one head shake.
                            v.pill.miss_seq += 1;
                        }
                        v.list_error = true;
                    }
                }
                if v.apps_dirty {
                    v.relist(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Rebuild searchable apps from raw data + config; evict stale icons.
    fn rebuild(&mut self, log_coverage: bool) {
        let before: std::collections::HashSet<AppId> = self.by_id.keys().cloned().collect();
        let (apps, cov) = build_apps(&self.raw, &self.meta, &self.config.search);
        if log_coverage {
            let total: usize = cov.values().sum();
            let per: Vec<String> = cov.iter().map(|(s, n)| format!("{s:?}={n}")).collect();
            log::info!("search coverage: {} apps, {} keywords: {}", apps.len(), total, per.join(" "));
        }
        self.by_id = apps.iter().enumerate().map(|(i, a)| (a.id.clone(), i)).collect();
        // Keep an icon only while the app and what it was drawn from (update
        // time, quiet/work flags) are unchanged; stale ones are re-requested.
        let (by_id, raw) = (&self.by_id, &self.raw);
        self.icons.retain(|id, (stamp, _)| by_id.get(id).is_some_and(|&i| (raw[i].updated_ms, raw[i].flags) == *stamp));
        // Icons dropped here (profile paused / resumed, app updated) must be
        // asked for again by the drawer too, not just the home prefetch.
        self.drawer_icons_requested = false;
        self.last_icon_query = None;
        // Usage is pruned only for real uninstalls, never for an app that is
        // just missing from this listing (locked profile, unmounted storage).
        let removed = events::take_removed();
        if !removed.is_empty() {
            let my = actions::my_serial();
            let before = self.state.clone();
            self.state.usage.retain(|id| {
                let serial = id.user_serial().unwrap_or(my);
                let gone = removed.iter().any(|(s, p)| *s == serial && p == id.package());
                !gone || by_id.contains_key(id)
            });
            if self.state != before {
                self.state_dirty = true;
            }
        }
        self.apps = apps;
        self.find_changed();
        // Ready before the first key.
        let _ = self.find.index.set(tang_core::search::Index::new(&self.apps, &self.config.search));
        if self.layout.home.add_new_apps && self.layout.seeded && !before.is_empty() {
            // Pixel's "Add app icons to Home screen": newly installed apps get a
            // home cell. A burst (profile unlocked, storage mounted) is not an install.
            let fresh: Vec<AppId> = self.apps.iter().map(|a| a.id.clone()).filter(|id| !before.contains(id)).collect();
            if (1..=3).contains(&fresh.len()) {
                let (cols, rows) = if self.home_dims.0 > 0 { self.home_dims } else { (self.layout.columns.min(lay::DEFAULT_COLUMNS), 4) };
                for id in fresh {
                    if !self.layout.on_home(&id) && !self.layout.in_dock(self.layout.default_workspace(), &id) && self.layout.pin_home(&id, cols, rows) {
                        log::info!("new app on home: {}", id.0);
                        self.layout_dirty = true;
                    }
                }
            }
        }
        if !self.layout.seeded && !self.apps.is_empty() {
            // First run with Phase 4: fill home + dock from usage (else A–Z).
            let now = now();
            let mut ranked: Vec<&LApp> = self.apps.iter().filter(|a| !self.config.search.is_hidden(&a.id)).collect();
            ranked.sort_by(|a, b| {
                let (sa, sb) = (self.state.usage.score(&a.id, now), self.state.usage.score(&b.id, now));
                sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
            });
            let ids: Vec<AppId> = ranked.iter().map(|a| a.id.clone()).collect();
            let (cols, rows) = if self.home_dims.0 > 0 { self.home_dims } else { (self.layout.columns.min(lay::DEFAULT_COLUMNS), 4) };
            if self.layout.seed(&ids, cols, rows) {
                log::info!("layout: seeded dock {} + home {}", self.layout.ws_dock(self.current_ws()).len(), self.layout.all_cells(self.layout.default_workspace()).count());
                self.layout_dirty = true;
            }
        }
        // Prefetch: most-used first.
        if self.icon_px > 0 {
            let now = now();
            let mut order: Vec<usize> = (0..self.raw.len()).collect();
            order.sort_by(|a, b| {
                let (sa, sb) = (self.state.usage.score(&self.apps[*a].id, now), self.state.usage.score(&self.apps[*b].id, now));
                sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
            });
            let keys: Vec<IconKey> = order.iter().take(30).map(|i| IconKey::new(&self.raw[*i], self.icon_px)).collect();
            self.worker.request(keys, false);
            // Everything on home and in the dock is visible without typing.
            let pinned: Vec<IconKey> = self
                .layout
                .home_icon_apps(self.layout.default_workspace())
                .iter()
                .filter_map(|id| self.by_id.get(id).map(|&i| IconKey::new(&self.raw[i], self.icon_px)))
                .collect();
            self.worker.request(pinned, true);
        }
    }

    fn save_layout(&mut self, cx: &mut Context<Self>) {
        // Any other change commits a pending removal (its Undo would
        // otherwise roll this change back too).
        if let Some(p) = self.pending_removal.take() {
            self.finish_removal(p);
        }
        // A live reorder preview is never written (a kill mid-drag must not
        // unpin the dragged app or keep its neighbours pushed aside).
        let mut layout = lay::layout_for_save(&self.layout, self.icon_reorder.as_ref().and_then(|r| r.snap.as_ref()));
        // A dropped widget still binding / configuring isn't saved (nor its
        // push-aside): a kill mid-configure must not leave a dead slot.
        if let Some(pw) = &self.pending_widget {
            widget_drag::unplace(&mut layout, pw, self.geo.cols.max(1), self.geo.rows.max(1));
        }
        let path = self.paths.layout.clone();
        let (w, gen) = (self.layout_writer.clone(), self.layout_writer.ticket());
        cx.background_executor().spawn(async move { w.write(gen, "layout.toml", || layout.save(&path)) }).detach();
    }

    /// The layout was just changed by a removal (`before` = as it was):
    /// show the Undo snackbar and defer the save and the widget host
    /// cleanup until it times out.
    pub(super) fn removed_with_undo(&mut self, before: lay::Layout, widgets: Vec<(i32, String)>, cx: &mut Context<Self>) {
        if let Some(p) = self.pending_removal.take() {
            // A second removal commits the first (one snackbar at a time).
            self.finish_removal(p);
            self.save_layout(cx);
        }
        self.removal_token += 1;
        let token = self.removal_token;
        self.pending_removal = Some(PendingRemoval { before, widgets, at: Instant::now(), token, touched: None });
        self.snack_out = None;
        cx.spawn(async move |this, cx| {
            let mut wait = UNDO_TIMEOUT;
            loop {
                cx.background_executor().timer(wait).await;
                // Some(next wait) while this removal is still pending and its
                // window has not run out; None once committed / undone / replaced.
                let next = this.update(cx, |v, cx| {
                    let p = v.pending_removal.as_ref().filter(|p| p.token == token)?;
                    let now = Instant::now();
                    if tang_core::shell::undo_expired(p.at, p.touched, v.touch_down, now) {
                        v.commit_removal(cx);
                        cx.notify();
                        return None;
                    }
                    let from = p.touched.map_or(p.at, |t| t.max(p.at));
                    Some(UNDO_TIMEOUT.saturating_sub(now.saturating_duration_since(from)).max(Duration::from_millis(100)))
                });
                match next {
                    Ok(Some(w)) => wait = w,
                    _ => break,
                }
            }
        })
        .detach();
    }

    /// Remove a placed widget behind the Undo snackbar.
    pub(super) fn remove_widget_with_undo(&mut self, id: i32, cx: &mut Context<Self>) {
        let before = self.layout.clone();
        let prov = self.layout.widgets.iter().find(|w| w.id == id).map(|w| w.provider.clone()).unwrap_or_default();
        self.layout.widgets.retain(|w| w.id != id);
        self.removed_with_undo(before, vec![(id, prov)], cx);
    }

    /// Host-side cleanup of a removal (no save).
    fn finish_removal(&mut self, p: PendingRemoval) {
        for (id, prov) in p.widgets {
            self.widget_removed(id, &prov);
        }
        self.snack_out = Some(Instant::now());
    }

    /// Snackbar timed out: the removal is final.
    fn commit_removal(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.pending_removal.take() else { return };
        self.finish_removal(p);
        self.save_layout(cx);
    }

    /// Undo: everything comes back where it was (icons FLIP home).
    fn undo_removal(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.pending_removal.take() else { return };
        // A live reorder preview is undone first (its snapshot would be stale).
        self.icon_reorder_revert();
        self.icon_reorder = None;
        let page = self.layout.current_page;
        self.layout = p.before;
        self.layout.current_page = page;
        self.snack_out = Some(Instant::now());
        self.icons_moving.set(true);
        self.buzz(actions::Haptic::Confirm);
        cx.notify();
    }

    /// "Gone with a bang · Undo" above the dock: rises and fades in, fades out.
    fn snackbar_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now = Instant::now();
        let rm = tang_ui::pill::reduce_motion();
        let k = |since: Instant| if rm { 1.0 } else { (now.saturating_duration_since(since).as_secs_f32() / SNACK_ANIM.as_secs_f32()).clamp(0.0, 1.0) };
        let (vis, live) = match (&self.pending_removal, self.snack_out) {
            (Some(p), _) => (k(p.at), true),
            (None, Some(out)) => (1.0 - k(out), false),
            _ => return None,
        };
        if vis <= 0.0 {
            return None;
        }
        // Rising or fading (a fade starts at vis = 1.0): keep frames coming
        // until it settles, or an idle screen leaves it stuck mid-exit.
        if vis < 1.0 || !live {
            self.icons_moving.set(true);
        }
        let t = self.themes.active();
        let g = self.geo;
        let e = vis * vis * (3.0 - 2.0 * vis);
        let mut bar = div().child(tang_ui::skin::level(e)).child(tang_ui::card(t).absolute().inset_0())
            .id("undo-snack")
            .absolute()
            .left(px(g.x0 + 8.0))
            .right(px(g.x0 + 8.0))
            .top(px(g.dock_top - 64.0 + 16.0 * (1.0 - e)))
            .h(px(48.0))
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .opacity(e)
            .child(div().ty(Type::P).text_color(c(t.text())).child("Gone with a bang"));
        if live {
            // The bar owns its touches: nothing under it (a tile's launch on
            // mouse-up, a page dot, the pill) also takes the tap.
            bar = bar
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    self.icon_btn("undo-snack-btn", "", "Undo", tang_ui::glyph::Glyph::Undo, t.accent(), 48.0).mr(px(-12.0)).on_click(cx.listener(|v, _, _w, cx| {
                        v.undo_removal(cx);
                    })),
                );
        }
        Some(bar.into_any_element())
    }

    /// Icon button for a common action ("prefer icons to text"): `glyph` at
    /// 24 px in `fg`, a `hit` px round hit area (48 by default), an 18 %
    /// `fg` disc while pressed, and the literal `label` for TalkBack and
    /// scripts.
    pub(super) fn icon_btn(&self, id: &'static str, key: impl Into<String>, label: impl Into<String>, glyph: tang_ui::glyph::Glyph, fg: tang_theme::Rgb, hit: f32) -> gpui::Stateful<gpui::Div> {
        let key: String = key.into();
        let name = format!("{id}:{key}");
        let rip = self.icon_btn_ripple(&name).map(|t| {
            let env = tang_ui::menu::ripple_env(t);
            tang_ui::menu::wave_burst(ca(fg, (0x2e as f32 * env.max(0.4)).round() as u8), t).absolute().left(px(hit / 2.0 - 20.0)).top(px(hit / 2.0 - 20.0)).size(px(40.0))
        });
        let el = div().id(gpui::ElementId::Name(name.clone().into())).relative().flex_none().size(px(hit)).rounded(px(hit / 2.0)).flex().items_center().justify_center()
            .children(self.a11y.mark(name.clone(), tang_core::a11y::Role::Button, label, tang_core::a11y::flag::CLICKABLE))
            .active(move |d| d.bg(ca(fg, 0x2e)))
            .children(rip)
            .child(tang_ui::glyph::glyph_at(glyph, c(fg), 24.0));
        self.icon_btn_press_hook(el, name)
    }

    /// A shared [`tang_ui::Button`] with its literal TalkBack label (disabled
    /// or busy buttons are marked DISABLED).
    pub(super) fn btn(&self, b: tang_ui::Button, inert: bool) -> gpui::Stateful<gpui::Div> {
        let t = self.themes.active();
        let (id, label) = b.id_label();
        let flag = if inert { tang_core::a11y::flag::DISABLED } else { tang_core::a11y::flag::CLICKABLE };
        b.render(t).children(self.a11y.mark(id.to_string(), tang_core::a11y::Role::Button, label.to_string(), flag))
    }

    /// Seconds into this icon button's press ripple, if it is playing (never
    /// under reduce motion); keeps frames coming while it runs.
    fn icon_btn_ripple(&self, name: &str) -> Option<f32> {
        if tang_ui::pill::reduce_motion() {
            return None;
        }
        let at = *self.icon_btn_pressed.borrow().get(name)?;
        let d = Instant::now().saturating_duration_since(at);
        if d >= tang_ui::menu::RIPPLE {
            return None;
        }
        self.icons_moving.set(true);
        Some(d.as_secs_f32())
    }

    /// Press starts the sine-wave ripple (design: Icon button motion).
    fn icon_btn_press_hook(&self, el: gpui::Stateful<gpui::Div>, name: String) -> gpui::Stateful<gpui::Div> {
        let pressed = self.icon_btn_pressed.clone();
        el.on_mouse_down(gpui::MouseButton::Left, move |_, window, _| {
            let mut m = pressed.borrow_mut();
            let now = Instant::now();
            m.retain(|_, at| now.saturating_duration_since(*at) < tang_ui::menu::RIPPLE);
            m.insert(name.clone(), now);
            window.refresh();
        })
    }

    /// Filled icon button (design: Icon button · Accent filled / Danger): a
    /// 40 px `disc` with the glyph in `fg`, centred in a `hit` px hit area;
    /// pressed dims the button (opacity 0.88; gpui has no child veil on an
    /// ancestor's press).
    pub(super) fn icon_btn_disc(&self, id: &'static str, key: impl Into<String>, label: impl Into<String>, glyph: tang_ui::glyph::Glyph, disc: tang_theme::Rgb, fg: tang_theme::Rgb, hit: f32) -> gpui::Stateful<gpui::Div> {
        let key: String = key.into();
        let name = format!("{id}:{key}");
        // The disc's own outline waves on press (plain circle at rest).
        let face = match self.icon_btn_ripple(&name) {
            // v2: a raised key, its glyph in the disc's colour.
            _ if tang_ui::skin::on() => div().relative().size(px(40.0)).flex().items_center().justify_center()
                .child(tang_ui::skin::piece(20.0, tang_ui::skin::Kind::Raised))
                .child(tang_ui::glyph::glyph_at(glyph, c(disc), 24.0)),
            Some(t) => div().relative().size(px(40.0)).flex().items_center().justify_center()
                .child(tang_ui::menu::wave_burst(c(disc), t).absolute().inset_0())
                .child(tang_ui::glyph::glyph_at(glyph, c(fg), 24.0)),
            None => div().size(px(40.0)).rounded(px(20.0)).bg(c(disc)).flex().items_center().justify_center().child(tang_ui::glyph::glyph_at(glyph, c(fg), 24.0)),
        };
        let el = div().id(gpui::ElementId::Name(name.clone().into())).relative().flex_none().size(px(hit)).flex().items_center().justify_center()
            .children(self.a11y.mark(name.clone(), tang_core::a11y::Role::Button, label, tang_core::a11y::flag::CLICKABLE))
            .active(|d| d.opacity(0.88))
            .child(face);
        self.icon_btn_press_hook(el, name)
    }

    /// FAB (design: FAB · Standard): 56 px in the current icon shape, accent
    /// fill, glyph in bg; press waves the shape's outline (sine ripple).
    pub(super) fn fab(&self, id: &'static str, label: impl Into<String>, glyph: tang_ui::glyph::Glyph, fill: tang_theme::Rgb, fg: tang_theme::Rgb) -> gpui::Stateful<gpui::Div> {
        const S: f32 = 48.0;
        let name = id.to_string();
        let face = match self.icon_btn_ripple(&name) {
            _ if tang_ui::skin::on() => div().absolute().inset_0(),
            Some(t) => div().absolute().inset_0().child(tang_ui::icon_wave(c(fill), t).size_full()),
            None => tang_ui::icon_fill(div().absolute().inset_0(), S, c(fill)),
        };
        let el = div().id(gpui::ElementId::Name(name.clone().into())).relative().flex_none().size(px(S))
            .children(self.a11y.mark(name.clone(), tang_core::a11y::Role::Button, label, tang_core::a11y::flag::CLICKABLE))
            .active(|d| d.opacity(0.88))
            .child(face)
            .child(div().absolute().inset_0().flex().items_center().justify_center().child(tang_ui::glyph::glyph_at(glyph, c(fg), 24.0)));
        self.icon_btn_press_hook(el, name)
    }

    /// Text field · Style=Pill chrome (design forms.py text_field_unified):
    /// r24 muted fill, accent 2 dp focus border + 4 dp accent halo at 18 %,
    /// and a trailing 48 dp ✓ that calls the same submit as the keyboard ✓.
    /// Focus, fill and the ✓'s empty/filled look all crossfade (tog 251/252);
    /// on blur the ✓ fades out and the value stays. The ✓ press plays the
    /// Icon button sine ripple (none under reduce motion). `fill` is the
    /// fill's own presence: 1.0 for always-shown pills, the edit level for
    /// edit-in-place fields that fold back into a label.
    /// `done` is the ✓'s element / a11y id. `live` gates the ✓ on the site's
    /// own state (folder: open and renaming). The ✓ stops its press from
    /// reaching the field's outside-tap blur, so a tap runs exactly the
    /// keyboard-DONE path (`on_field_submit`) once. The halo is drawn outside
    /// the 48 dp box, so the pill's layout height stays 48.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pill_field(&self, id: &'static str, done: &'static str, f: FocusedField, body: AnyElement, fill: f32, live: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = self.themes.active();
        let key = tkey(id);
        let focused = self.focused == Some(f);
        let foc = self.tog(251, key, focused).clamp(0.0, 1.0);
        // v2 (recordings): the pill is a latex well pressed into the paper.
        let paper = self.glass_menus();
        let has = self.tog(252, key, self.field_state(f).is_some_and(|s| !s.text().is_empty())).clamp(0.0, 1.0);
        let fill = if paper { 0.0 } else { fill.max(foc).clamp(0.0, 1.0) };
        let accent = c(t.accent());
        let muted = c(popup::muted(t));
        let mix = |a: gpui::Rgba, b: gpui::Rgba, k: f32| gpui::Rgba { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k, a: a.a + (b.a - a.a) * k };
        // ✓: muted ring + text_dim check when empty, accent disc + bg check with text.
        let ink = mix(c(t.text_dim()), c(t.bg()), has);
        let (disc, ring) = (tang_ui::enter::fade(accent, has), tang_ui::enter::fade(muted, 1.0 - has));
        // The press waves the same disc and ring in place of the plain ones
        // (the wave starts and settles on the plain circle: no step).
        let face = match self.icon_btn_ripple(id) {
            Some(tt) => div().relative().size(px(40.0)).flex().items_center().justify_center()
                .child(tang_ui::menu::wave_burst(disc, tt).absolute().inset_0())
                .child(tang_ui::menu::wave_ring(ring, tt, 2.0).absolute().inset_0())
                .child(tang_ui::glyph::glyph_at(tang_ui::glyph::Glyph::Check, ink, 24.0)),
            None => div().size(px(40.0)).rounded(px(20.0)).bg(disc).border_2().border_color(ring).flex().items_center().justify_center()
                .child(tang_ui::glyph::glyph_at(tang_ui::glyph::Glyph::Check, ink, 24.0)),
        };
        // motion: static (the ✓ fades in and out with focus, opacity foc)
        let done_el = if foc > 0.0 {
            let pressed = self.icon_btn_pressed.clone();
            let el = div().id(done).relative().flex_none().size(px(48.0)).flex().items_center().justify_center()
                .children(self.a11y.mark(done, tang_core::a11y::Role::Button, "Done", tang_core::a11y::flag::CLICKABLE))
                .opacity(foc)
                .active(|d| d.opacity(0.88))
                .child(face)
                // motion: static (press starts the ripple; nothing drawn here)
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    // Keep the press from the field's outside-tap blur and the
                    // pill's own tap: the ✓ submits, it doesn't blur first.
                    cx.stop_propagation();
                    let mut m = pressed.borrow_mut();
                    let now = Instant::now();
                    m.retain(|_, at| now.saturating_duration_since(*at) < tang_ui::menu::RIPPLE);
                    m.insert(id.to_string(), now);
                    window.refresh();
                })
                // motion: static (a release handler, nothing drawn)
                .on_mouse_up(gpui::MouseButton::Left, cx.listener(move |v, _, w, cx| {
                    cx.stop_propagation();
                    if live && v.focused == Some(f) {
                        v.on_field_submit(f, w, cx);
                    }
                    cx.notify();
                }));
            Some(el)
        } else {
            None
        };
        div().id(id).relative().flex_none()
            // Halo: outside the box (absolute, -4 dp), so it never moves layout.
            // No focus halo (user, 2026-12-04): the 2 dp accent border alone marks focus.
            .child(
                div().relative().h(px(48.0)).pl(px(16.0)).rounded(px(24.0))
                    .when(paper, |d| d.child(div().absolute().inset(px(-2.0)).child(tang_ui::skin::piece(24.0, tang_ui::skin::Kind::Well))))
                    // A keystroke waves this box's fill and border (text_motion::key_wave).
                    .map(|d| match self.key_wave(f) {
                        Some(tw) => d.child(tang_ui::text_motion::key_wave(tang_ui::enter::fade(muted, fill), Some((tang_ui::enter::fade(accent, foc), 2.0)), 24.0, tw).absolute().inset_0()),
                        None => d.bg(tang_ui::enter::fade(muted, fill)).border_2().border_color(tang_ui::enter::fade(accent, foc)),
                    })
                    .flex().items_center().text_color(c(t.text()))
                    // No ✓: matching 16 dp on the right, so a hugging pill
                    // (open folder name) centres its text.
                    .when(done_el.is_none(), |d| d.pr(px(16.0)))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(body))
                    .children(done_el),
            )
    }

    /// One home / dock icon: tap launches, label per the grid rule.
    fn tile(&self, key: (&'static str, usize), item: &Item, from: lay::Source, icon: f32, cell_w: f32, label: bool, cx: &mut Context<Self>) -> AnyElement {
        self.tile_in(key, item, from, icon, cell_w, label, None, None, cx)
    }

    /// [`Self::tile`] with the caller's cell styling (`cell`) applied to the
    /// tile's own box instead of a wrapper div: the drawer draws ~70 of these
    /// every frame (2026-12-03 frame budget). Shortcut / folder / ghost tiles
    /// still get a wrapper.
    #[allow(clippy::too_many_arguments)]
    fn tile_in(&self, key: (&'static str, usize), item: &Item, from: lay::Source, icon: f32, cell_w: f32, label: bool, cell: Option<CellFx>, icon_top: Option<f32>, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active();
        let wrap = |el: AnyElement, cell: Option<CellFx>| match cell {
            Some(f) => f(div().id(("tile-cell", key.1)).w(px(cell_w)).flex().flex_col().items_center().child(el), 1.0).into_any_element(),
            None => el,
        };
        if let Item::Shortcut(sc) = item {
            return wrap(self.shortcut_tile(key, sc, from, icon, cell_w, label, cx), cell);
        }
        if let Item::Folder(fid) = item {
            return wrap(self.folder_tile(key, fid, from, icon, cell_w, label, cx), cell);
        }
        let Item::App(id) = item else {
            return wrap(div().w(px(cell_w)).into_any_element(), cell);
        };
        let Some(&i) = self.by_id.get(id) else {
            // Pinned but not listed (uninstalled, profile locked or removed):
            // a dim placeholder so the cell reads as taken; long-press lifts it
            // (drop on Remove to clear it). It never becomes a folder target.
            return wrap(self.ghost_tile(key, id, from, icon, cell_w, cx), cell);
        };
        let app = &self.apps[i];
        let paused = app.paused;
        // Welcome / folder overrides: the face draws at icon·scale, centred
        // in the icon's own box (gpui can't scale a subtree).
        let fx = self.tile_fx(&from);
        let box_icon = icon;
        let icon = icon * fx.face_scale;
        // Real icons arrive already masked to the system shape (LauncherBridge.iconInto).
        let face = self.icon_face(id, icon, &app.label);
        // Drawer tiles keep one element id per app, not per slot: a filter
        // key moves every app to a new slot, and slot ids rebuilt each tile's
        // springs and hit state on the first key (2026-12-04 keytrace).
        let eid: (&'static str, usize) = if key.0 == "drawer" { (key.0, tkey(id) as usize) } else { key };
        // Icon as a sticker with motion: press / lift / launch / settle / refuse / appear.
        let moments = self.icon_moments.get(id).copied().unwrap_or_default();
        let lifted = self.menu.as_ref().is_some_and(|m| &m.id == id && m.closing.is_none())
            || self.drag.as_ref().is_some_and(|d| d.lifted && d.item == Item::App(id.clone()) && d.from == from);
        let motion = tang_ui::IconMotion {
            pressed: self.tile_down.as_ref() == Some(id) && !lifted,
            lifted,
            launch_at: moments.launch,
            settle_at: moments.settle,
            reject_at: moments.reject,
            // Drawer icons pop in, staggered, when the drawer opens.
            appear_at: matches!(from, lay::Source::External).then_some(self.drawer_opened_at).flatten().map(|at| tang_ui::stagger(at, key.1.min(tang_motion::Stagger::ENTER.cap as usize))),
        };
        // Notification badge (top-right), Pixel-style: one notification is the
        // dot, two or more the count (ROADMAP Phase 12, line 262). The bridge's
        // count is ≥ 1; a 0 from a parse fallback keeps today's dot.
        let badge = self.notif_for(id).map_or(NotifBadge::None, |n| NotifBadge::for_count(n.count.max(1)));
        let dotted = badge != NotifBadge::None;
        // Icon pack in use but this app is not in it (tinted fallback):
        // 8 dp highlight dot, 2 dp surface ring, bottom-left (top-right is notifications).
        let uncovered = !self.pack_covers.is_empty() && {
            let r = &self.raw[i];
            !self.pack_covers.contains(&(r.pkg.clone(), r.cls.clone()))
        };
        let icon_painted = (self.icon_bounds.clone(), id.clone(), self.icon_clip.clone());
        // Welcome burst: the ripple's waving disc behind the launched icon.
        let burst = self.welcome_burst(id).map(|bt| {
            self.icons_moving.set(true);
            let r = box_icon / 2.0 + 4.0;
            let env = tang_ui::menu::ripple_env(bt);
            tang_ui::menu::wave_burst(ca(t.accent(), (0x99 as f32 * env).round() as u8), bt)
                .absolute()
                .left(px(icon / 2.0 - r))
                .top(px(icon / 2.0 - r))
                .size(px(2.0 * r))
        });
        let pad = (box_icon - icon) / 2.0;
        // Burst, paint probe and badges ride inside the sticker's box (no
        // wrapper div per tile, 2026-12-03 drawer frame budget).
        let mut extras: Vec<AnyElement> = Vec::new();
        // Where the icon is painted (launch origin, TalkBack). A grid that
        // knows the icon's place in the tile (`icon_top`: top-aligned,
        // centred) records it from the tile's long-press probe instead: one
        // canvas fewer per drawer tile (2026-12-03 frame budget).
        let icon_probe = icon_top.map(|y| (icon_painted.clone(), y));
        if icon_top.is_none() {
            extras.push(
                canvas(|_, _, _| {}, move |b, _, window, _| {
                    icon_painted.0.borrow_mut().push((b, icon_painted.1.clone()));
                    // What is visible of it (scroll clip) for TalkBack.
                    icon_painted.2.borrow_mut().push(b.intersect(&window.content_mask().bounds));
                }).absolute().inset_0().into_any_element(),
            );
        }
        // C16 (P8 dot): both dots pop in (LAUNCH) and shrink out (CLOSE x0.5)
        // around their spot; first sight is at rest.
        extras.extend(
            {
                let s = self.tog(220, tkey(&id), dotted);
                notif_badge(t, badge, icon, s).map(|d| d.into_any_element())
            }
        );
        extras.extend(
            {
                let s = self.tog(221, tkey(&id), uncovered);
                (s > 0.0).then(|| {
                    let ds = 12.0 * s.max(0.0);
                    let o = -4.0 + (12.0 - ds) / 2.0;
                    div().absolute().bottom(px(o)).left(px(o)).size(px(ds)).rounded(px(ds / 2.0)).opacity(s.clamp(0.0, 1.0)).bg(c(t.highlight())).border_2().border_color(c(t.surface()))
                })
            }.map(|d| d.into_any_element())
        );
        let (img_el, moving) =
            tang_ui::animated_icon_with(t, SharedString::from(format!("{}-{}-{}", eid.0, eid.1, id.0)), motion, icon, face, tang_ui::pill::reduce_motion(), extras);
        if moving {
            self.icons_moving.set(true);
        }
        // The centring box only when the face is scaled (welcome / folder
        // fx); at rest the icon already fills it.
        let img_el = if pad == 0.0 {
            img_el
        } else {
            div().pl(px(pad)).pt(px(pad)).w(px(box_icon + tang_ui::icon::motion::SHADOW)).h(px(box_icon + tang_ui::icon::motion::SHADOW)).child(img_el).into_any_element()
        };
        // The welcome burst draws behind the icon: its own box, only then.
        let img_el = match burst {
            Some(b) => div().relative().child(b).child(img_el).into_any_element(),
            None => img_el,
        };
        // Measured in the face and size label_text draws (P); never ellipsized.
        let text = if label { self.grid_label_memo(&app.label, cell_w, cx) } else { None };
        let id = id.clone();
        // Same touch long-press as result rows: opens the popup on this tile.
        let entity = cx.entity().downgrade();
        let lp_id = id.clone();
        let dragged = self.drag.as_ref().is_some_and(|d| d.lifted && d.from == from);
        let painted = self.tile_bounds.clone();
        // The copy the popup's Remove takes: this cell / slot / folder entry.
        let inst = match (&from, key.0) {
            (lay::Source::Home(p), _) => lay::Instance::Home(*p),
            (lay::Source::Dock(i), _) => lay::Instance::Dock(*i),
            (lay::Source::External, "folder-app") => self.folder_open.clone().map_or(lay::Instance::None, lay::Instance::Folder),
            (lay::Source::External, _) => lay::Instance::None,
        };
        let long_press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _cx| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                painted.borrow_mut().push((visible, lp_id.clone(), inst.clone()));
                if let Some(((ib, iid, iclip), y)) = &icon_probe {
                    let side = px(box_icon + tang_ui::icon::motion::SHADOW);
                    let b = gpui::Bounds::new(gpui::point(bounds.origin.x + (bounds.size.width - side) / 2.0, bounds.origin.y + px(*y)), gpui::size(side, side));
                    ib.borrow_mut().push((b, iid.clone()));
                    iclip.borrow_mut().push(b.intersect(&window.content_mask().bounds));
                }
                let (entity, id, from, inst) = (entity.clone(), lp_id.clone(), from.clone(), inst.clone());
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let opened = entity.update(cx, |v, cx| {
                        if v.edit_open() || v.menu_open() || v.drag.is_some() || v.preview.is_some() || v.rec.open {
                            return false;
                        }
                        if v.drawer_open() && !matches!(from, lay::Source::External) {
                            // Home under the drawer: raw listeners ignore occlusion.
                            return false;
                        }
                        // Dense grids get the same popup + armed drag as any
                        // grid: the preview bubble took over long-press, so apps
                        // could no longer be dragged.
                        v.drag = Some(Drag { item: Item::App(id.clone()), from: from.clone(), start: e.position, pos: e.position, lifted: false, lifted_at: None });
                        v.open_menu(id.clone(), inst.clone(), bounds.center().y.into(), cx);
                        if let Some(m) = &mut v.menu {
                            // Point at this tile, not the left edge of a result row.
                            m.x = Some(bounds.center().x.into());
                        }
                        cx.notify();
                        true
                    });
                    if opened {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        let dim = {
            let pz = self.tog(120, tkey(&id), paused).clamp(0.0, 1.0);
            let dg = self.tog(121, tkey(&id), dragged).clamp(0.0, 1.0);
            (1.0 - 0.55 * pz * (1.0 - dg)) * (1.0 - 0.75 * dg)
        };
        let el = div()
            .id(eid)
            .relative()
            .child(long_press)
            .w(px(cell_w))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            // Paused work profile: greyed like Pixel; a tap asks to unpause.
            // C17 (P10): pausing / unpausing and the drag-source dim tween (FADE).

            .child(img_el)
            .children(text.map(|s| tang_ui::label_text(s, LABEL_TEXT, t.text(), t.bg())))
            .on_mouse_down(MouseButton::Left, cx.listener({
                let id = id.clone();
                move |v, _: &MouseDownEvent, _w, cx| {
                    v.tile_down = Some(id.clone());
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, w, cx| {
                v.tile_down = None;
                if v.menu_open() || v.drag.is_some() {
                    cx.notify();
                    return;
                }
                let scale = w.scale_factor();
                let width: f32 = w.viewport_size().width.into();
                v.launch_id(&id, e.position.y.into(), scale, width, cx);
                cx.notify();
            }));
        match cell {
            Some(f) => f(el, dim).into_any_element(),
            None => el.opacity(dim).into_any_element(),
        }
    }

    /// A drawer cell on its way out of a filter (see the FLIP in `drawer_view`):
    /// face, shadow, notification dot and label as the live tile draws them
    /// at rest, nothing else.
    fn leaving_tile(&self, i: usize, icon: f32, cell_w: f32, label: bool, cell: CellFx, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active();
        let app = &self.apps[i];
        let sh = tang_ui::icon::motion::SHADOW;
        let face = div()
            .relative()
            .flex_none()
            .w(px(icon + sh))
            .h(px(icon + sh))
            .child(tang_ui::icon_fill_at(sh, sh, icon, c(t.text())))
            .child(div().absolute().top_0().left_0().child(self.icon_face(&app.id, icon, &app.label)))
            // Keep the notification badge it had, so nothing pops as it leaves.
            // motion: static (the live tile's badge, carried into its fade-out)
            .when(self.notif_for(&app.id).is_some(), |d| {
                let badge = self.notif_for(&app.id).map_or(NotifBadge::None, |n| NotifBadge::for_count(n.count.max(1)));
                match notif_badge_rest(t, badge, icon) {
                    Some(el) => d.child(el),
                    None => d,
                }
            });
        // Paused work profile stays greyed (the live tile's dim).
        let dim = 1.0 - 0.55 * self.tog(120, tkey(&app.id), app.paused).clamp(0.0, 1.0);
        let text = if label { self.grid_label_memo(&app.label, cell_w, cx) } else { None };
        let el = div()
            .id(("drawer-leaving", i))
            .relative()
            .w(px(cell_w))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .child(face)
            .children(text.map(|s| tang_ui::label_text(s, LABEL_TEXT, t.text(), t.bg())));
        cell(el, dim).into_any_element()
    }

    /// [`Self::leaving_tile`] as ONE canvas in one box: the face, shadow, dot
    /// and label are painted, not laid out (2026-12-04 keytrace: the first
    /// filter key builds ~33 fading cells, ~3.5 ms of new elements). Falls
    /// back to the element tile while the icon is a letter face or fading in.
    fn leaving_painted(&self, i: usize, icon: f32, cell_w: f32, cell_h: f32, label: bool, cell: CellFx, cx: &mut Context<Self>) -> AnyElement {
        let app = &self.apps[i];
        let image = match self.icons.get(&app.id) {
            Some((_, im)) if !self.icon_arrived.contains_key(&app.id) => im.clone(),
            _ => return self.leaving_tile(i, icon, cell_w, label, cell, cx),
        };
        let t = self.themes.active();
        let dim = 1.0 - 0.55 * self.tog(120, tkey(&app.id), app.paused).clamp(0.0, 1.0);
        let text = if label { self.grid_label_memo(&app.label, cell_w, cx) } else { None };
        let badge = self.notif_for(&app.id).map_or(NotifBadge::None, |n| NotifBadge::for_count(n.count.max(1)));
        // A count is shaped text; the painted path can't draw it, so those
        // cells keep the element tile (dots stay painted).
        if badge.label().is_some() {
            return self.leaving_tile(i, icon, cell_w, label, cell, cx);
        }
        let text: Option<SharedString> = text.map(Into::into);
        let dot = badge == NotifBadge::Dot;
        let (shadow_c, accent, surface, text_c, bg) = (c(t.text()), c(t.accent()), c(t.surface()), t.text(), t.bg());
        let sh = tang_ui::icon::motion::SHADOW;
        let paint = move |b: gpui::Bounds<gpui::Pixels>, _: (), window: &mut Window, cx: &mut App| {
            let face = icon + sh;
            let ox = b.origin.x + px((cell_w - face) / 2.0);
            let oy = b.origin.y;
            let sq = |x: f32, y: f32, s: f32| gpui::Bounds::new(gpui::point(ox + px(x), oy + px(y)), gpui::size(px(s), px(s)));
            if !tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) { tang_ui::paint_icon_fill(sq(sh, sh, icon), shadow_c, window, cx); }
            let ib = sq(0.0, 0.0, icon);
            let _ = window.paint_image(ib, ib, gpui::Corners::default(), image.clone(), 0, false);
            if dot {
                // motion: static (the live tile's dot, carried into its fade-out)
                let d = (icon * 0.25).clamp(8.0, 12.0);
                let db = sq(icon + 1.0 - d, -1.0, d);
                window.paint_quad(gpui::quad(db, px(d), accent, px(2.0), surface, gpui::BorderStyle::Solid));
            }
            if let Some(s) = &text {
                let size = tang_ui::rem(LABEL_TEXT).to_pixels(window.rem_size());
                let font = gpui::Font { family: tang_ui::Type::P.family().into(), weight: tang_ui::Type::P.weight(), ..gpui::font(tang_ui::Type::P.family()) };
                let line_h = (cell_h - face - 4.0).max(0.0);
                let ty = oy + px(face + 4.0);
                for (dx, col) in [(1.0f32, ca(bg, 0xb0)), (0.0, c(text_c))] {
                    let run = gpui::TextRun { len: s.len(), font: font.clone(), color: col.into(), background_color: None, underline: None, strikethrough: None };
                    let line = window.text_system().shape_line(s.clone(), size, &[run], None);
                    let x = b.origin.x + (px(cell_w) - line.width) / 2.0 + px(dx);
                    let _ = line.paint(gpui::point(x, ty + px(dx)), px(line_h), gpui::TextAlign::Left, None, window, cx);
                }
            }
        };
        let el = div()
            .id(("drawer-leaving", i))
            .relative()
            .flex_none()
            .w(px(cell_w))
            .h(px(cell_h))
            .child(canvas(|_, _, _| (), paint).absolute().inset_0());
        cell(el, dim).into_any_element()
    }

    /// C14 (P6): the icon face; a real icon that just arrived fades in
    /// (FADE x0.5, 120 ms under reduce) over its letter face, which is
    /// released once the image is opaque. Never an empty slot.
    fn icon_face(&self, id: &AppId, size: f32, label: &str) -> AnyElement {
        let t = self.themes.active();
        let Some((_, image)) = self.icons.get(id) else {
            return tang_ui::letter_face(t, size, label).into_any_element();
        };
        let image = img(image.clone()).size(px(size));
        let Some(&at) = self.icon_arrived.get(id) else { return image.into_any_element() };
        let el = at.elapsed().as_secs_f32();
        let a = if tang_ui::pill::reduce_motion() {
            (el / (tang_motion::tokens::RM_IN_MS as f32 / 1000.0)).min(1.0)
        } else {
            static S: tang_motion::sampled::Sampled = tang_motion::sampled::Sampled::new(tang_motion::SpringCfg::new(3200.0, 114.0, 1.0));
            S.get().since(el, self.motion_k_raw()).0
        };
        if a >= 1.0 {
            return image.into_any_element();
        }
        self.icons_moving.set(true);
        div()
            .relative()
            .size(px(size))
            .child(tang_ui::letter_face(t, size, label))
            .child(div().absolute().top_0().left_0().opacity(a.clamp(0.0, 1.0)).child(image))
            .into_any_element()
    }

    /// Level 0..1 (may overshoot going on) of a small toggle at `site` for
    /// `key` (see `tang_ui::flip::Toggles`); keeps frames coming while it moves.
    fn tog(&self, site: u16, key: u64, on: bool) -> f32 {
        let (v, moving) = self.toggles.level(&(site, key), on, Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
        if moving {
            self.icons_moving.set(true);
        }
        v
    }

    /// 0..1 crossfade of exactly `ms` (time-scaled) at `site` for `key`;
    /// keeps frames coming while it moves. Sites must not be shared with `tog`.
    pub(crate) fn fade(&self, site: u16, key: u64, on: bool, ms: u64) -> f32 {
        let (v, moving) = self.toggles.fade(&(site, key), on, Instant::now(), self.motion_k_raw(), ms);
        if moving {
            self.icons_moving.set(true);
        }
        v
    }

    /// Boxed text field chrome (Style=Boxed) for field `key`: focus border +
    /// halo and error border crossfade over 120 ms (sites 251/252); when the
    /// error appears ONE head shake at half travel, timed from that moment
    /// and allowed to finish if the error clears (none under reduce motion).
    fn boxed_field(&self, t: &tang_theme::Theme, key: u64, on: bool, err: bool, wave: Option<f32>) -> gpui::Div {
        let f = self.fade(251, key, on, 120);
        let e = self.fade(252, key, err, 120);
        let now = Instant::now();
        let start = {
            let mut m = self.boxed_err.borrow_mut();
            let slot = m.entry(key).or_insert((err, None));
            if err && !slot.0 {
                slot.1 = Some(now);
            }
            slot.0 = err;
            slot.1
        };
        let dx = match start {
            Some(at) if !tang_ui::pill::reduce_motion() => {
                let (dx, moving) = tang_ui::menu::card_shake(at, now, self.motion_k_raw());
                if moving {
                    self.icons_moving.set(true);
                }
                dx
            }
            _ => 0.0,
        };
        tang_ui::text_field::boxed_chrome(t, popup::muted(t), f, e, dx, wave)
    }

    /// Seconds into field `f`'s key wave; keeps frames coming while it plays.
    pub(super) fn key_wave(&self, f: FocusedField) -> Option<f32> {
        let t = self.field_state(f)?.key_wave()?;
        self.icons_moving.set(true);
        Some(t)
    }

    /// P5: the text to draw for a rolling value (see `tang_ui::flip::Texts`).
    fn roll(&self, site: u16, key: u64, text: impl Into<String>) -> tang_ui::flip::Rolled {
        let r = self.texts.roll(&(site, key), text.into(), Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
        if r.moving {
            self.icons_moving.set(true);
        }
        r
    }

    /// A rolled text in a clipped box (P5): the value moves inside its own line.
    fn rolled(&self, site: u16, key: u64, text: impl Into<String>) -> gpui::Div {
        let r = self.roll(site, key, text);
        div().overflow_hidden().child(div().relative().top(px(r.dy)).opacity(r.alpha).child(r.text))
    }

    /// Level of something that appeared (first sight enters from 0).
    fn appear_lv(&self, site: u16, key: u64) -> f32 {
        let (v, moving) = self.toggles.appear(&(site, key), Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
        if moving {
            self.icons_moving.set(true);
        }
        v.clamp(0.0, 1.0)
    }


    /// A rect that springs (LIFT, closed form) from where it was drawn to `to`.
    fn spring_rect(&self, st: &std::cell::RefCell<Option<([f32; 4], [f32; 4], Instant)>>, to: [f32; 4]) -> [f32; 4] {
        let now = Instant::now();
        let k = self.motion_k_raw();
        let mut st = st.borrow_mut();
        let at_now = |s: &([f32; 4], [f32; 4], Instant)| -> ([f32; 4], bool) {
            let (e, mv) = tang_motion::sampled::since(tang_motion::tokens::LIFT, now.saturating_duration_since(s.2).as_secs_f32(), k);
            let (a, b) = (s.0, s.1);
            ([a[0] + (b[0] - a[0]) * e, a[1] + (b[1] - a[1]) * e, a[2] + (b[2] - a[2]) * e, a[3] + (b[3] - a[3]) * e], mv)
        };
        match *st {
            Some(s) if s.1 == to => {}
            Some(s) => { let (c0, _) = at_now(&s); *st = Some((c0, to, now)); }
            None => *st = Some((to, to, now)),
        }
        let (r, mv) = at_now(&st.unwrap());
        if mv {
            self.icons_moving.set(true);
        }
        r
    }

    fn ghost_alpha(&self) -> f32 {
        let Some(at) = self.drag.as_ref().and_then(|d| d.lifted_at) else { return 0.35 };
        static S: tang_motion::sampled::Sampled = tang_motion::sampled::Sampled::new(tang_motion::SpringCfg::new(3200.0, 114.0, 1.0));
        let (e, moving) = S.get().since(at.elapsed().as_secs_f32(), self.motion_k_raw());
        if moving {
            self.icons_moving.set(true);
        }
        1.0 - 0.65 * e.clamp(0.0, 1.0)
    }

    fn ghost_tile(&self, key: (&'static str, usize), id: &AppId, from: lay::Source, icon: f32, cell_w: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active();
        let name = id.package().rsplit('.').next().unwrap_or("?").to_string();
        let entity = cx.entity().downgrade();
        let (lp_id, lp_from) = (id.clone(), from.clone());
        let long_press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _cx| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                let (entity, id, from) = (entity.clone(), lp_id.clone(), lp_from.clone());
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let took = entity.update(cx, |v, cx| {
                        if v.menu_open() || v.drag.is_some() || v.drawer_open() {
                            return false;
                        }
                        v.buzz(actions::Haptic::LongPress);
                        v.drag = Some(Drag { item: Item::App(id.clone()), from: from.clone(), start: e.position, pos: e.position, lifted: false, lifted_at: None });
                        cx.notify();
                        true
                    });
                    if took {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .id(key)
            .relative()
            .child(long_press)
            .w(px(cell_w))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            // C32 (P10): the ghost dims 1 → 0.35 over FADE x0.5 from the lift.
            .opacity(self.ghost_alpha())
            .child(tang_ui::letter_tile(t, icon, &name))
            .into_any_element()
    }

    /// Folder tile: outlined `surface` square; ≥ 40 dp shows a 2×2 preview,
    /// smaller the initial with a count badge. Tap opens, long-press gives
    /// the folder menu (and lifts it into a drag past the slop).
    #[allow(clippy::too_many_arguments)]
    fn folder_tile(&self, key: (&'static str, usize), fid: &str, from: lay::Source, icon: f32, cell_w: f32, label: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active();
        let Some(f) = self.layout.folder(fid) else { return div().w(px(cell_w)).into_any_element() };
        let name = f.name.clone();
        let face = if icon >= 40.0 {
            let mini = ((icon - 12.0) / 2.0).floor();
            let cells: Vec<AnyElement> = f
                .apps
                .iter()
                .take(4)
                .map(|a| match self.icons.get(a) {
                    Some((_, im)) => img(im.clone()).size(px(mini)).into_any_element(),
                    None => {
                        let l = self.by_id.get(a).map(|&i| self.apps[i].label.clone()).unwrap_or_default();
                        tang_ui::letter_tile(t, mini, &l).into_any_element()
                    }
                })
                .collect();
            div().flex().flex_wrap().gap(px(2.0)).w(px(mini * 2.0 + 2.0)).children(cells).into_any_element()
        } else {
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .font_family(tang_ui::GLYPH_FAMILY).text_size(tang_ui::rem(icon * 0.4 / tang_ui::font_scale().max(0.1)))
                .text_color(c(t.text()))
                .child(name.chars().next().unwrap_or('F').to_string())
                .child(
                    div().absolute().top(px(-4.0)).right(px(-4.0)).px_1().rounded(px(8.0)).bg(c(t.accent())).text_color(c(t.bg()))
                        .ty(Type::Label).child(f.apps.len().to_string()),
                )
                .into_any_element()
        };
        let ts = cx.text_system().clone();
        let fits = |s: &str| tang_ui::label_fits(tang_ui::measure_cx(&ts, s, Type::P), cell_w);
        // motion: static (label text is fixed per tile)
        let text = label.then(|| lay::grid_label(&name, cell_w, fits)).and_then(|l| match l {
            Label::Full(s) | Label::Truncated(s) => Some(s),
            Label::None => None,
        });
        let entity = cx.entity().downgrade();
        let (lp_fid, lp_from) = (fid.to_string(), from.clone());
        let dragged = self.drag.as_ref().is_some_and(|d| d.lifted && d.from == from);
        let long_press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _cx| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                let (entity, fid, from) = (entity.clone(), lp_fid.clone(), lp_from.clone());
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let took = entity.update(cx, |v, cx| {
                        if v.menu_open() || v.drag.is_some() || v.drawer_open() || v.folder_menu.is_some() {
                            return false;
                        }
                        v.buzz(actions::Haptic::LongPress);
                        v.drag = Some(Drag { item: Item::Folder(fid.clone()), from: from.clone(), start: e.position, pos: e.position, lifted: false, lifted_at: None });
                        v.folder_menu = Some((fid.clone(), e.position));
                        cx.notify();
                        true
                    });
                    if took {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        let open_id = fid.to_string();
        let ax = self.a11y.mark(format!("folder/{fid}"), tang_core::a11y::Role::Button, tang_core::a11y::folder(&name, f.apps.len()), tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::LONG_CLICKABLE);
        div()
            .id(key)
            .relative()
            .child(long_press)
            .children(ax)
            .w(px(cell_w))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .when(dragged, |d| d.opacity(0.25))
            .child({
                // Welcome wiggle / folder catch: the face dips into place on SETTLE.
                let dip = self.folder_settle.get(fid).map_or(0.0, |&at| {
                    let (dur, ease) = tang_ui::motion_ext::sampled_easing({ let (a, b, m) = tang_ui::icon::motion::SETTLE_SPRING; gpui::SpringConfig::new(a, b, m) }, 0.001);
                    let k = tang_ui::menu::shorten(self.welcome_k.get());
                    let x = Instant::now().saturating_duration_since(at).as_secs_f32() / k / dur.as_secs_f32();
                    if Instant::now() < at || x < 1.0 {
                        self.icons_moving.set(true);
                    }
                    if Instant::now() < at || x >= 1.0 { 0.0 } else { tang_ui::icon::motion::PRESS * (1.0 - ease(x)) }
                });
                // Icon puff on open (decorative one-shot), drawn larger and centred.
                let puff = self.folder_motion.as_ref().filter(|m| m.id == fid && !m.closing).map_or(1.0, |m| {
                    tang_ui::folder_motion::puff(m.opened_at.elapsed().as_secs_f32() * 1000.0, self.welcome_k.get())
                });
                let grow = icon * (puff - 1.0) / 2.0;
                // Live face bounds: the card grows out of this box.
                // Grid folders are raised like icons; dock folders sit on the glass.
                let in_dock = matches!(from, lay::Source::Dock(_));
                let faces = (self.folder_faces.clone(), fid.to_string(), self.folder_faces_painted.clone());
                // A folder aggregates: any app inside with a notification draws
                // the plain dot, never a sum (ROADMAP Phase 12, line 262).
                let badge = NotifBadge::folder(f.apps.iter().map(|a| self.notif_for(a).is_some_and(|n| n.count > 0)));
                let bs = self.tog(224, tkey(fid), badge != NotifBadge::None);
                div().relative().size(px(icon)).flex_none()
                    .child(canvas(|_, _, _| {}, move |b, _, _, _| {
                        faces.0.borrow_mut().insert(faces.1.clone(), b);
                        faces.2.borrow_mut().push((b, in_dock));
                    }).absolute().inset_0())
                    .child(
                        // Folder shapes match icon shapes: a 2 px outline in
                        // the icon's corner shape, the face inset inside it.
                        // Under the paper look a dock folder is a clear glass panel (the shader draws it).
                        { let clear = in_dock && tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed);
                          folder_face_box(icon + 2.0 * grow, if clear { gpui::transparent_black().into() } else { c(t.text()) }, if clear { gpui::transparent_black().into() } else { c(t.surface()) }, face) }.absolute().top(px(dip - grow)).left(px(dip - grow)),
                    )
                    .children(notif_badge(t, badge, icon, bs))
            })
            .children(text.map(|s| tang_ui::label_text(s, LABEL_TEXT, t.text(), t.bg())))
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, _w, cx| {
                if v.menu_open() || v.drag.is_some() || v.folder_menu.is_some() {
                    return;
                }
                v.open_folder(&open_id, Some(e.position));
                let f = open_id.clone();
                v.soak_note("folder-open", move |s, d| s.folder_used(d, &f), cx);
                cx.notify();
            }))
            .into_any_element()
    }

    /// Open folder `id`: rings bloom around `at` (the tap's up position;
    /// None = the face centre). A re-tap mid-close reverses with the velocity kept.
    fn open_folder(&mut self, id: &str, at: Option<gpui::Point<gpui::Pixels>>) {
        use tang_ui::icon::motion::{FADE_SPRING, LAUNCH_SPRING};
        self.folder_open = Some(id.to_string());
        match &mut self.folder_motion {
            Some(m) if m.id == id => {
                m.p.cfg = LAUNCH_SPRING;
                m.p.retarget(1.0);
                m.scrim.retarget(1.0);
                m.closing = false;
                m.caught = false;
            }
            _ => {
                let mut p = Spring::with(LAUNCH_SPRING, 0.0, 0.0, 0.0);
                p.release(0.0, 1.0);
                self.folder_motion = Some(FolderMotion {
                    id: id.to_string(),
                    p,
                    scrim: Spring::with(FADE_SPRING, 0.0, 0.0, 1.0),
                    opened_at: Instant::now(),
                    closing: false,
                    caught: false,
                    press: at.map(|p| (f32::from(p.x), f32::from(p.y))),
                    page: 0,
                    page_at: None,
                    page_dir: 1.0,
                    down: None,
                    pan_dx: 0.0,
                    pages: std::cell::Cell::new(1),
                    layout: Default::default(),
                });
                self.buzz(actions::Haptic::ClockTick);
            }
        }
    }

    /// Close the folder ring: no longer interactive at once; the apps fly
    /// home to the face on CLOSE, keeping their velocity.
    fn close_folder(&mut self) {
        self.folder_open = None;
        if let Some(m) = &mut self.folder_motion {
            m.closing = true;
            m.p.cfg = tang_ui::icon::motion::CLOSE_SPRING;
            m.p.retarget(0.0);
            m.scrim.retarget(0.0);
        }
    }

    /// Per-frame folder springs; returns whether another frame is needed.
    fn folder_tick(&mut self, dt: f32, k: f32) -> bool {
        let Some(m) = &mut self.folder_motion else { return false };
        // Folder deleted or emptied while open: jump closed.
        if self.layout.folder(&m.id).is_none_or(|f| f.apps.is_empty()) {
            self.folder_motion = None;
            if self.folder_open.is_some() {
                self.folder_open = None;
            }
            return false;
        }
        m.p.step(dt, k);
        m.scrim.step(dt, k);
        if m.closing && !m.caught && m.p.pos <= 0.0 {
            // The apps reached the face: it catches them (a commit, like the page snap).
            m.caught = true;
            let id = m.id.clone();
            if k > 0.0 {
                self.folder_settle.insert(id, Instant::now());
            }
            self.buzz(actions::Haptic::ClockTick);
        }
        let m = self.folder_motion.as_ref().unwrap();
        if m.closing && m.p.settled() {
            self.folder_motion = None;
            return false;
        }
        let since = m.opened_at.elapsed().as_secs_f32() * 1000.0;
        let puffing = since < tang_ui::folder_motion::PUFF_MS.max(RING_BURST_MS) * k.max(0.0);
        let paging = m.page_at.is_some_and(|at| at.elapsed().as_secs_f32() * 1000.0 < RING_PAGE_MS * k.max(0.0));
        !(m.p.settled() && m.scrim.settled()) || puffing || paging
    }

    /// Page through a multi-page ring (sideways swipe on the scrim).
    fn folder_page(&mut self, dir: i32) {
        let Some(m) = &mut self.folder_motion else { return };
        let pages = m.pages.get().max(1);
        let next = (m.page as i32 + dir).clamp(0, pages as i32 - 1) as usize;
        if next != m.page {
            m.page = next;
            m.page_at = Some(Instant::now());
            m.page_dir = dir.signum() as f32;
            self.buzz(actions::Haptic::ClockTick);
        }
    }

    /// The open folder (motion-polish 3R): rings of apps around the press
    /// point, a centre puck, a name pill with Rename, pager dots and caption.
    fn folder_ring_view(&self, vw: f32, vh: f32, top: f32, bottom: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use tang_core::radial::{radial_layout, Point as RP, RadialSpec, SafeRect};
        use tang_ui::folder_motion as fm;
        let Some(m) = self.folder_motion.as_ref() else { return vec![] };
        let fid = m.id.clone();
        let Some(f) = self.layout.folder(&fid).cloned() else { return vec![] };
        let live = !m.closing;
        let p = m.p.pos;
        let scrim = m.scrim.pos.clamp(0.0, 1.0);
        let t = self.themes.active();
        let k_motion = self.welcome_k.get();
        let face = self.folder_faces.borrow().get(&fid).copied();
        let face_icon = face.map_or(48.0, |b| f32::from(b.size.width));
        let icon = face_icon.clamp(40.0, 64.0);
        let face_c = face.map_or((vw / 2.0, vh / 2.0), |b| (f32::from(b.origin.x) + face_icon / 2.0, f32::from(b.origin.y) + f32::from(b.size.height) / 2.0));
        let in_dock = face.is_some_and(|b| f32::from(b.origin.y) >= self.geo.dock_top - 1.0);
        // Real insets; grid folders keep out of the dock band, dock folders may use it.
        // `bottom` already includes the IME while renaming.
        let floor = vh - bottom;
        // Grid folders also keep below the home header (wordmark, Lowdown,
        // stacked widgets) so no app or the name pill lands on its text.
        let face_top = face.map_or(vh, |b| f32::from(b.origin.y));
        let g = &self.geo;
        let face_row = ((face_top - g.grid_y0) / g.cell_h.max(1.0)).round().max(0.0) as u32;
        let placed = self.layout.page_widgets(self.current_ws()).into_iter().filter_map(|w| w.at.map(|a| (a.row, w.rows as u32)));
        let hrows = tang_core::radial::header_rows(placed, face_row);
        // No header above: keep the old status-bar top (don't lose the band above the grid).
        let top = if hrows == 0 { top } else { tang_core::radial::home_safe_top(top, g.grid_y0 + hrows as f32 * g.cell_h, face_top, in_dock) };
        // Dock folders keep above the command bar (it stays on top of the scrim).
        let bar = if self.geo.pill_top > top { self.geo.pill_top - 4.0 } else { floor };
        let safe = SafeRect { l: 16.0, t: top, r: vw - 16.0, b: if in_dock || self.geo.dock_top <= top { floor.min(bar) } else { self.geo.dock_top.min(floor) } };
        // The ring centres on the collapsed folder tile (not the touch point);
        // radial_layout clamps it into the safe rect.
        let press = face_c;
        let spec = RadialSpec::new(icon);
        let key = format!("{press:?}{}{}{safe:?}{icon}{in_dock}", f.apps.len(), m.page);
        let cached = m.layout.borrow().as_ref().filter(|(k, _)| *k == key).map(|(_, l)| l.clone());
        let lay_r = cached.unwrap_or_else(|| {
            let l = radial_layout(RP::new(press.0, press.1), f.apps.len(), m.page, safe, &spec, in_dock, false);
            *m.layout.borrow_mut() = Some((key, l.clone()));
            l
        });
        m.pages.set(lay_r.pages);
        let page = m.page.min(lay_r.pages - 1);
        let rings = spec.rings();
        let centre = (lay_r.centre.x, lay_r.centre.y);
        let mini = fm::preview_mini(face_icon);
        let dragged = self.drag.as_ref().and_then(|d| match &d.item {
            Item::App(a) if d.lifted => Some(a.clone()),
            _ => None,
        });
        // Page cross-fade: slots slide in 24 dp from the swipe side.
        let page_q = m.page_at.map_or(1.0, |at| {
            if k_motion <= 0.0 {
                return 1.0;
            }
            let x = (at.elapsed().as_secs_f32() * 1000.0 / k_motion / RING_PAGE_MS).clamp(0.0, 1.0);
            if x < 1.0 {
                self.icons_moving.set(true);
            }
            1.0 - (1.0 - x) * (1.0 - x)
        });
        let face_of = |a: &AppId, size: f32| match self.icons.get(a) {
            Some((_, im)) => img(im.clone()).size(px(size)).into_any_element(),
            None => {
                let l = self.by_id.get(a).map(|&i| self.apps[i].label.clone()).unwrap_or_default();
                tang_ui::letter_face(t, size, &l).into_any_element()
            }
        };
        let mut els: Vec<AnyElement> = Vec::new();
        let mut idx_in_ring = [0usize; 2];
        for (i, slot) in lay_r.slots.iter().enumerate() {
            let k = page * lay_r.page_cap + i;
            let Some(a) = f.apps.get(k) else { break };
            if dragged.as_ref() == Some(a) {
                continue;
            }
            let ring = slot.ring as usize;
            // Per-ring stagger: inner k·24 ms, outer from 96 ms (4 steps), 24 ms each.
            let order = idx_in_ring[ring] + if ring == 1 { 4 } else { 0 };
            idx_in_ring[ring] += 1;
            let pk = if m.closing { fm::close_q(p) } else { fm::child_p(p, order) };
            // From: preview slot k (< 4, first page) at mini scale; others the face centre, alpha 0.
            let preview = page == 0 && k < 4 && mini > 0.0 && face.is_some();
            let from = if preview { fm::preview_slot(face_c, k, face_icon) } else { face_c };
            let mut to = (slot.pos.x + m.page_dir * 24.0 * (1.0 - page_q), slot.pos.y);
            // In-folder reorder: slide from the old slot (no jump).
            let slid = self.folder_slide.borrow().get(a).copied();
            if let Some((from_p, at)) = slid {
                let q = if k_motion <= 0.0 { 1.0 } else { (at.elapsed().as_secs_f32() / (FOLDER_SLIDE.as_secs_f32() * k_motion)).clamp(0.0, 1.0) };
                if q >= 1.0 {
                    self.folder_slide.borrow_mut().remove(a);
                } else {
                    let e = 1.0 - (1.0 - q) * (1.0 - q);
                    to = (from_p.0 + (to.0 - from_p.0) * e, from_p.1 + (to.1 - from_p.1) * e);
                    self.icons_moving.set(true);
                }
            }
            let pos = (from.0 + (to.0 - from.0) * pk, from.1 + (to.1 - from.1) * pk);
            let small = if mini > 0.0 { mini / icon } else { 0.3 };
            let mut scale = small + (1.0 - small) * pk.clamp(0.0, 1.0);
            let mut alpha = if preview { 1.0 } else { pk.clamp(0.0, 1.0) };
            if m.closing && pk < 0.3 {
                // Last 30 % home: fade and shrink so 8+ icons don't pile up.
                let q = pk.max(0.0) / 0.3;
                alpha *= q;
                scale = small + (scale - small) * q;
            }
            alpha *= page_q;
            if live && pk >= 0.98 && page_q >= 1.0 {
                els.push(
                    div().absolute().left(px(pos.0 - 32.0)).top(px(pos.1 - icon / 2.0)).w(px(64.0))
                        .child(self.tile(("folder-app", k), &Item::App(a.clone()), lay::Source::External, icon, 64.0, false, cx))
                        .into_any_element(),
                );
            } else {
                let size = icon * scale;
                els.push(div().absolute().left(px(pos.0 - size / 2.0)).top(px(pos.1 - size / 2.0)).opacity(alpha).child(face_of(a, size)).into_any_element());
            }
        }
        // Pager dots under the folder tile.
        // motion: static (page count is fixed while open; dots fade with the scrim)
        let dots = (lay_r.pages > 1).then(|| {
            let mut row = div().absolute().left(px(centre.0 - 40.0)).top(px(centre.1 + 30.0)).w(px(80.0)).flex().justify_center().gap(px(6.0)).opacity(scrim);
            for i in 0..lay_r.pages {
                // P10: the current page's dot tweens its colour.
                let on = self.tog(226, tkey((&fid, i)), i == page).clamp(0.0, 1.0);
                let (a, b) = (gpui::Rgba::from(ca(t.text(), 0x66)), gpui::Rgba::from(c(t.accent())));
                let col = gpui::Rgba { r: a.r + (b.r - a.r) * on, g: a.g + (b.g - a.g) * on, b: a.b + (b.b - a.b) * on, a: a.a + (b.a - a.a) * on };
                row = row.child(div().size(px(6.0)).rounded(px(3.0)).bg(col));
            }
            row.into_any_element()
        });
        // Name pill + Rename above the outermost ring used (flips below at the top).
        let used_r = if lay_r.slots.iter().any(|s| s.ring == 1) { rings[1].0 } else { rings[0].0 };
        let pill_h = 48.0;
        let cap_h = if lay_r.pages > 1 { 20.0 } else { 0.0 };
        let above = centre.1 - used_r - icon / 2.0 - 12.0 - pill_h - cap_h;
        // No app labels in an open folder: the pill sits right below the ring.
        let label_h = 0.0;
        let pill_y = if above >= top + 8.0 { above } else { (centre.1 + used_r + icon / 2.0 + label_h + 12.0).min(vh - bottom - pill_h - cap_h) };
        let pill_w = 280.0f32.min(vw - 32.0);
        let pill_x = (centre.0 - pill_w / 2.0).clamp(16.0, vw - 16.0 - pill_w);
        let renaming = self.folder_rename.as_ref().is_some_and(|(id, _)| *id == fid);
        // C10 (P9 field <-> label, P8 ring): the field's fill and ring fade in
        // and out around the same text, so nothing swaps at once.
        let fl = self.tog(98, tkey(&fid), renaming).clamp(0.0, 1.0);
        let body: AnyElement = if renaming {
            self.text_field_el("folder-name-field", FocusedField::FolderRename, &tang_ui::text_field::TextFieldStyle::from_theme(t), "Name", cx)
        } else if tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) {
            // On the folder's light glass the name is the paper's ink, not the accent.
            div().text_color(c(tang_ui::wall_text_pair(t.text(), t.bg()).0)).child(f.name.clone()).into_any_element()
        } else {
            f.name.clone().into_any_element()
        };
        // Text field · Pill: fill, ring, halo and ✓ fade with the edit (fl).
        let name: AnyElement = self.pill_field("folder-name-pill", "folder-name-done", FocusedField::FolderRename, body, fl, live && renaming, cx).into_any_element();
        let rename_id = fid.clone();
        let old = f.name.clone();
        use tang_core::a11y::{self as ax, flag as axf, Role as AxRole};
        let ax_title = self.a11y.mark("folder-title", AxRole::View, f.name.clone(), axf::HEADING);
        // Tap the name to rename (no separate Rename button).
        let ax_rename = (!renaming).then(|| self.a11y.mark("folder-rename", AxRole::Button, ax::folder_action(ax::FolderAction::Rename, &f.name), axf::CLICKABLE)).flatten();
        // The name pill is the field: tap the name to edit it in place; ✓
        // (or the keyboard's ✓) submits. The ✓ fades in with the field.
        let paper = tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed);
        let pill = div().absolute().left(px(pill_x)).top(px(pill_y)).w(px(pill_w)).flex().flex_col().items_center().opacity(scrim)
            .child(
                // Resting chip; it hands over to the Pill field's own fill and
                // ring as the edit fades in (fl), so only one outline shows.
                // Under the paper look the resting chip is glass (the shader
                // draws it, merged into the folder's palette): no fill or ring.
                div().h(px(pill_h)).flex().items_center().rounded(px(pill_h / 2.0))
                    .bg(tang_ui::enter::fade(ca(t.surface(), tang_ui::tokens::CARD_ALPHA).into(), (1.0 - fl) * if paper { 0.0 } else { 1.0 }))
                    .border(px(tang_ui::tokens::BORDER)).border_color(tang_ui::enter::fade(c(t.text()), (1.0 - fl) * if paper { 0.0 } else { 1.0 })).when(live, |d| d.occlude())
                    .when(paper, |d| d.text_color(c(tang_ui::wall_text_pair(t.text(), t.bg()).0)))
                    .when(paper, |d| { let seen = self.folder_label_painted.clone(); d.relative().child(canvas(|_, _, _| {}, move |b, _, _, _| seen.set(Some(b))).absolute().inset_0()) })
                    .child(
                        div().id("folder-name").relative().min_h(px(48.0)).flex().items_center().max_w(px(pill_w)).child(name).children(ax_title).children(ax_rename)
                            // motion: static (a click handler, nothing drawn)
                            .when(live && !renaming, |d| d.on_click(cx.listener(move |v, _, _w, cx| {
                                v.start_folder_rename(rename_id.clone(), old.clone());
                                cx.notify();
                            }))),
                    )
            )
            // motion: static (fixed while open; the pill fades with the scrim)
            .when(lay_r.pages > 1, |d| d.child(div().mt_1().px_2().py(px(2.0)).rounded(px(8.0)).bg(ca(t.surface(), tang_ui::tokens::CARD_ALPHA)).ty(Type::Label).text_color(c(t.text())).child(RING_PAGES_HINT)));
        // Tether: only when the centre slid ≥ 32 dp; accent dots, gently waved.
        let mut tether: Vec<AnyElement> = Vec::new();
        if lay_r.shift >= 32.0 {
            let (dx, dy) = (centre.0 - press.0, centre.1 - press.1);
            let len = dx.hypot(dy).max(1.0);
            let (nx, ny) = (-dy / len, dx / len);
            let n = (len / 6.0) as usize;
            for i in 0..=n {
                let s = i as f32 / n.max(1) as f32;
                let w = if k_motion > 0.0 { 2.0 * (s * 3.0 * std::f32::consts::TAU).sin() } else { 0.0 };
                let (x, y) = (press.0 + dx * s + nx * w, press.1 + dy * s + ny * w);
                tether.push(div().absolute().left(px(x - 1.0)).top(px(y - 1.0)).size(px(2.0)).rounded(px(1.0)).bg(ca(t.accent(), (0xff as f32 * scrim).round() as u8)).into_any_element());
            }
        }
        // Centre burst at the press point (decorative one-shot).
        let bt = m.opened_at.elapsed().as_secs_f32();
        // motion: static (a one-shot ripple driven by its own envelope)
        let burst = (live && k_motion > 0.0 && bt / k_motion < RING_BURST_MS / 1000.0).then(|| {
            self.icons_moving.set(true);
            let bt = bt / k_motion;
            let r = rings[0].0 * (bt / (RING_BURST_MS / 1000.0)).clamp(0.2, 1.0);
            let env = tang_ui::menu::ripple_env(bt);
            tang_ui::menu::wave_burst(ca(t.accent(), (0x55 as f32 * env).round() as u8), bt)
                .absolute().left(px(press.0 - r)).top(px(press.1 - r)).size(px(2.0 * r))
                .into_any_element()
        });
        // Under the paper look the glass palette sits under this scrim: keep it
        // light so the glass still reads.
        let scrim_a = if tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) { 0.0 } else { 0x8c as f32 };
        let scrim_el = div().id("folder-scrim").absolute().inset_0().bg(ca(t.bg(), (scrim_a * scrim).round() as u8));
        let scrim_el = if live {
            scrim_el
                .occlude()
                .children(self.a11y.mark(format!("{}folder", crate::a11y::COVER), AxRole::Button, ax::CLOSE_FOLDER, axf::DISMISSABLE))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, e: &MouseDownEvent, _w, _cx| {
                    if let Some(m) = &mut v.folder_motion {
                        m.down = Some((f32::from(e.position.x), f32::from(e.position.y)));
                    }
                }))
                // On Android a drag arrives as a scroll-wheel pan (no mouse-up):
                // a sideways pan pages, and never reaches the home pager.
                .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, _w, cx| {
                    cx.stop_propagation();
                    let d = e.delta.pixel_delta(px(16.0));
                    let Some(m) = v.folder_motion.as_mut() else { return };
                    m.down = None;
                    if matches!(e.touch_phase, TouchPhase::Started) {
                        m.pan_dx = 0.0;
                    }
                    m.pan_dx += f32::from(d.x);
                    if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                        let dx = std::mem::take(&mut m.pan_dx);
                        log::debug!("folder ring pan dx {dx:.1}");
                        if dx.abs() > 48.0 {
                            v.folder_page(if dx < 0.0 { 1 } else { -1 });
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|v, e: &MouseUpEvent, _w, cx| {
                    let Some(down) = v.folder_motion.as_mut().and_then(|m| m.down.take()) else { return };
                    let (dx, dy) = (f32::from(e.position.x) - down.0, f32::from(e.position.y) - down.1);
                    if dx.abs() > 48.0 && dx.abs() > dy.abs() && v.folder_motion.as_ref().is_some_and(|m| m.pages.get() > 1) {
                        v.folder_page(if dx < 0.0 { 1 } else { -1 });
                    } else {
                        v.finish_folder_rename();
                        v.close_folder();
                    }
                    cx.notify();
                }))
        } else {
            scrim_el
        };
        let mut out = vec![scrim_el.into_any_element()];
        out.extend(burst);
        out.extend(tether);
        out.extend(dots);
        out.extend(els);
        out.push(pill.into_any_element());
        out
    }

    /// Start renaming a folder: its name pre-selected (Android rename convention).
    fn start_folder_rename(&mut self, id: String, old: String) {
        self.folder_field = text_input::single(&old, text_input::cap::FOLDER);
        self.folder_field.edit.select_all();
        self.folder_field.show_handles(true);
        self.folder_rename = Some((id, old));
        self.focus_field(FocusedField::FolderRename);
    }

    /// Commit (or revert an empty) folder name.
    fn finish_folder_rename(&mut self) {
        if let Some((id, old)) = self.folder_rename.take() {
            if let Some(f) = self.layout.folder_mut(&id) {
                if f.name.trim().is_empty() {
                    f.name = old;
                }
            }
            self.blur_field();
            self.layout_dirty = true;
        }
    }

    /// Folder long-press menu: Open · Rename · Ungroup · Remove folder…
    fn folder_menu_view(&self, vw: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((fid, at)) = self.folder_menu.clone() else { return vec![] };
        // B4: a drag lift exits the menu (fx), drawn fading under the drag.
        if self.drag.as_ref().is_some_and(|d| d.lifted) && !self.fx.folder_menu.mounted() {
            return vec![];
        }
        let Some(f) = self.layout.folder(&fid) else { return vec![] };
        let t = self.themes.active();
        let w = 256.0;
        let x = (f32::from(at.x) - w / 2.0).clamp(12.0, vw - w - 12.0);
        let y = (f32::from(at.y) - 260.0).max(40.0);
        use tang_core::a11y::{self as ax, flag as axf, Role as AxRole};
        let row = |id: &'static str, g: popup::Glyph, label: &'static str, danger: bool| {
            let r = popup::Row::new(g, label);
            popup::row(t, id, if danger { r.danger() } else { r })
                .relative()
                .children(self.a11y.mark(id, AxRole::Button, label, axf::CLICKABLE))
        };
        let (a, b, cc, d) = (fid.clone(), fid.clone(), fid.clone(), fid.clone());
        vec![
            div().id("folder-menu-scrim").absolute().inset_0().occlude()
                .children(self.a11y.mark(crate::a11y::SCRIM, AxRole::Button, ax::CLOSE_MENU, axf::DISMISSABLE))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.folder_menu = None;
                    v.drag = None;
                    cx.notify();
                }))
                .into_any_element(),
            tang_ui::card(t)
                .absolute().left(px(x)).top(px(y)).w(px(w)).py_1().occlude().flex().flex_col()
                .children(self.a11y.mark("folder-menu-pane", AxRole::Pane, ax::folder_menu(&f.name, f.apps.len()), 0))
                .child(div().px_4().pt_2().ty(Type::Label).text_color(c(t.text_dim())).child(format!("FOLDER · {} · {} IN THE GANG", f.name.to_uppercase(), f.apps.len())))
                .child(row("fm-open", popup::Glyph::Open, ax::FM_OPEN, false).on_click(cx.listener(move |v, _, _w, cx| {
                    v.folder_menu = None;
                    v.drag = None;
                    v.open_folder(&a, None);
                    cx.notify();
                })))
                .child(row("fm-rename", popup::Glyph::Keyboard, ax::FM_RENAME, false).on_click(cx.listener(move |v, _, _w, cx| {
                    v.folder_menu = None;
                    v.drag = None;
                    let old = v.layout.folder(&b).map(|f| f.name.clone()).unwrap_or_default();
                    v.open_folder(&b, None);
                    v.start_folder_rename(b.clone(), old);
                    cx.notify();
                })))
                .child(row("fm-ungroup", popup::Glyph::Widgets, ax::FM_UNGROUP, false).on_click(cx.listener(move |v, _, _w, cx| {
                    v.folder_menu = None;
                    v.drag = None;
                    let ws = v.current_ws();
                    let (cols, rows) = (v.geo.cols.max(1), v.geo.rows.max(1));
                    if v.layout.ungroup(ws, &cc, cols, rows) {
                        v.save_layout(cx);
                    } else {
                        actions::toast("No room on this thang to break that gang.");
                    }
                    cx.notify();
                })))
                .child(row("fm-remove", popup::Glyph::Uninstall, ax::FM_REMOVE, true).on_click(cx.listener(move |v, _, _w, cx| {
                    v.folder_menu = None;
                    v.drag = None;
                    v.folder_confirm_remove = Some(d.clone());
                    cx.notify();
                })))
                .into_any_element(),
        ]
    }

    fn folder_remove_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let fid = self.folder_confirm_remove.clone()?;
        let f = self.layout.folder(&fid)?;
        let t = self.themes.active();
        let n = f.apps.len();
        Some(
            div().id("folder-remove").absolute().inset_0().occlude().children(self.a11y.mark(format!("{}folder-remove", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_SHEET, tang_core::a11y::flag::DISMISSABLE)).bg(tang_ui::scrim(tang_theme::Rgb(0), 0x80)).flex().flex_col().justify_end()
                .child(
                    tang_ui::card(t).m_3().p_4().flex().flex_col().gap_3()
                        .child(div().ty(Type::H3).text_color(c(t.text())).child(format!("Ditch “{}”?", f.name)))
                        .child(tang_ui::danger_callout(t, format!("Its {n} apps hang back in the drawer.")))
                        .child(
                            tang_ui::button_pair()
                                .child(self.btn(tang_ui::button("fr-cancel", "Cancel").outlined().split(), false).on_click(cx.listener(|v, _, _w, cx| {
                                    v.folder_confirm_remove = None;
                                    cx.notify();
                                })))
                                .child(self.btn(tang_ui::button("fr-ok", "Remove folder").danger().split(), false).on_click(cx.listener(move |v, _, _w, cx| {
                                    v.layout.remove_folder(&fid);
                                    v.folder_confirm_remove = None;
                                    v.save_layout(cx);
                                    cx.notify();
                                }))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// A pinned app shortcut: the app's icon with a shortcut badge; tap starts
    /// it, long-press drags it (drop it outside the grid to remove it).
    fn shortcut_tile(&self, key: (&'static str, usize), sc: &lay::PinnedShortcut, from: lay::Source, icon: f32, cell_w: f32, label: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active();
        let img_el = match self.icons.get(&sc.app) {
            Some((_, image)) => img(image.clone()).size(px(icon)).into_any_element(),
            None => tang_ui::letter_tile(t, icon, &sc.label).into_any_element(),
        };
        // ~0.6 em per character at the label's (scaled) size; no chip padding now.
        let ts = cx.text_system().clone();
        let fits = |s: &str| tang_ui::label_fits(tang_ui::measure_cx(&ts, s, Type::P), cell_w);
        // motion: static (label text is fixed per tile)
        let text = label.then(|| lay::grid_label(&sc.label, cell_w, fits)).and_then(|l| match l {
            Label::Full(s) | Label::Truncated(s) => Some(s),
            Label::None => None,
        });
        let entity = cx.entity().downgrade();
        let item = Item::Shortcut(sc.clone());
        let lp_item = item.clone();
        let dragged = self.drag.as_ref().is_some_and(|d| d.lifted && d.from == from);
        let lp_from = from.clone();
        let long_press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _cx| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                let (entity, item, from) = (entity.clone(), lp_item.clone(), lp_from.clone());
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let took = entity.update(cx, |v, cx| {
                        if v.edit_open() || v.menu_open() || v.drag.is_some() || v.rec.open || (v.drawer_open() && !matches!(from, lay::Source::External)) {
                            return false;
                        }
                        v.buzz(actions::Haptic::LongPress);
                        v.drag = Some(Drag { item: item.clone(), from: from.clone(), start: e.position, pos: e.position, lifted: false, lifted_at: None });
                        cx.notify();
                        true
                    });
                    if took {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        let sc2 = sc.clone();
        let badge = lay::snap_size(icon * 0.36);
        let ax = self.a11y.mark(format!("shortcut/{:?}/{}", sc.app, sc.id), tang_core::a11y::Role::Button, format!("{}, shortcut", sc.label), tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::LONG_CLICKABLE);
        div()
            .id(key)
            .relative()
            .children(ax)
            .child(long_press)
            .w(px(cell_w))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .when(dragged, |d| d.opacity(0.25))
            .child(
                div().relative().size(px(icon)).child(img_el).child(
                    div().absolute().right(px(-2.0)).bottom(px(-2.0)).size(tang_ui::rem(badge)).rounded(tang_ui::rem(badge)).bg(c(t.accent()))
                        .border_2().border_color(c(t.surface())).flex().items_center().justify_center()
                        .font_family(tang_ui::GLYPH_FAMILY).text_size(tang_ui::rem(badge * 0.6)).text_color(c(t.bg())).child("↗"),
                ),
            )
            .children(text.map(|s| tang_ui::label_text(s, LABEL_TEXT, t.text(), t.bg())))
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, w, cx| {
                if v.menu_open() || v.drag.is_some() {
                    return;
                }
                let Some(r) = v.by_id.get(&sc2.app).map(|&i| v.raw[i].clone()) else { return };
                let scale = w.scale_factor();
                let y: f32 = e.position.y.into();
                let top = ((y - 30.0) * scale) as i32;
                let width: f32 = w.viewport_size().width.into();
                if actions::start_shortcut(&r, &sc2.id, [0, top, (width * scale) as i32, top + (60.0 * scale) as i32]) {
                    v.state.usage.record(&sc2.app, now());
                    v.find.hits.borrow_mut().clear();
                    v.save_state(cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// Home: wordmark, the pinned grid of the default workspace, then the
    /// dock (no background or labels, thin divider above its top row).
    fn home_view(&mut self, vw: f32, avail: f32, (left, top): (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let cols = lay::clamp_columns(self.layout.columns, vw);
        let cell_w = lay::cell_width(vw, cols);
        let icon = lay::grid_icon_for(cell_w, cols);
        let labels = self.layout.home.labels && cell_w >= 40.0;
        // Rows pitch like columns (the design's even key spacing), plus the label.
        let cell_h = lay::grid_cell_h(cell_w, icon, if labels { label_h() + 4.0 } else { 0.0 });
        let dock = self.layout.ws_dock(self.current_ws()).clone();
        let slot_w = (vw - 24.0) / dock.icons_per_row as f32;
        let dock_icon = lay::dock_icon(slot_w);
        let chevron_h = if self.layout.home.swipe_drawer { 12.0 } else { 0.0 };
        let dock_h = dock.rows as f32 * (dock_icon + DOCK_GAP) + DOCK_PAD_TOP + dock_pad_bottom() + chevron_h;
        let bare_dock_h = dock_h;
        // The page dots' pill is taller than the swipe hint: the rows give it some
        // of their slack, but never a whole row.
        let dots = self.dots_count() > 1;
        let dots_room = if dots && {
            let rows = |d: f32| lay::home_rows(0.0, avail - d, cell_h);
            rows(dock_h + DOTS_ROOM) == rows(dock_h)
        } { DOTS_ROOM } else { 0.0 };
        let dock_h = dock_h + dots_room;
        // The grid runs from the status bar to the dock; the Tang wordmark is
        // a widget occupying its top rows (removable, 1–3 rows tall).
        // The lowdown and wordmark are Tang widgets now (tang_widgets.rs).
        let lowdown_h = 0.0;
        let total_rows = lay::home_rows(0.0, avail - dock_h - lowdown_h, cell_h);
        // Rows share the whole height: the remainder would sit above the
        // grid as a dead band the top widget can't move into.
        let cell_h = if total_rows > 0 { ((avail - dock_h - lowdown_h) / total_rows as f32).max(cell_h) } else { cell_h };
        let wm_rows = (self.layout.home.wordmark_rows as u32).min(total_rows.saturating_sub(1));
        let wm_h = wm_rows as f32 * cell_h;
        // Older layouts kept some widgets unplaced (a stack above the grid):
        // give them real grid slots once, so they lift / move / resize like
        // any Android widget. Same look; the stack below is only a fallback
        // for read-only layouts. Portrait only (landscape is a temporary
        // view), and once per layout (`stack_placed`), so no per-frame work.
        let landscape = vw > avail + top;
        if !self.layout.stack_placed && !self.layout.read_only && !landscape && total_rows > 0 && self.layout.place_stacked_widgets(cols, total_rows) {
            log::info!("placed stacked widgets on the grid ({cols}×{total_rows})");
            self.layout_dirty = true;
        }
        // A [[folder]] no cell or dock slot places is invisible forever
        // (old page-removal bug, restored backups): rescue it onto the home
        // grid once per session rather than dropping it.
        if !self.layout.orphans_checked && !self.layout.read_only && !landscape && total_rows > 0 {
            self.layout.orphans_checked = true;
            let (rescued, left) = self.layout.rescue_orphan_folders(cols, total_rows);
            if !rescued.is_empty() {
                log::info!("rescued orphaned folders onto the grid: {rescued:?}");
                self.layout_dirty = true;
            }
            if !left.is_empty() {
                log::warn!("orphaned folders with no free cell, kept in layout: {left:?}");
            }
        }
        // Android widgets stack under the wordmark, full grid width.
        let mut top_rows = wm_rows;
        let mut wrects: Vec<(i32, [f32; 4])> = Vec::new();
        let page_id = self.layout.grid_page_id(self.current_ws());
        let cur_ws = self.current_ws();
        for w in self.layout.widgets.iter().filter(|w| w.at.is_none() && self.layout.widget_on(w, cur_ws, &page_id)) {
            let r = (w.rows as u32).min(total_rows.saturating_sub(1 + top_rows));
            if r == 0 {
                continue;
            }
            wrects.push((w.id, [left + 12.0, top + top_rows as f32 * cell_h, vw - 24.0, r as f32 * cell_h]));
            top_rows += r;
        }
        let stack_h = top_rows as f32 * cell_h;
        let rows = total_rows - top_rows;
        let ws = self.current_ws();
        let cells: Vec<Cell> = self.layout.cells(ws).clone();
        self.home_dims = (cols, rows);
        // Launcher3: rows are absolute from the top (`cellY`), no gravity.
        let blocked = lay::with_widget_blocks(&cells, &self.layout.page_widgets(ws), cols, None);
        let used = rows;
        // Offsets from the home area's top-left; render adds the insets.
        // Window coordinates (insets included) so target_at works mid-build.
        self.geo = Geo {
            x0: GRID_GUTTER + left,
            grid_y0: stack_h + top,
            top,
            left,
            cell_w,
            cell_h,
            cols,
            rows,
            pill_top: avail + top,
            dock_bottom: avail + top - dock_pad_bottom(),
            dock_top: avail - dock_h + top,
            slot_w,
            dock_row_h: dock_icon + DOCK_GAP,
        };
        // Placed app widgets: their slot in the grid.
        let full_top = self.geo.dock_top - rows as f32 * cell_h;
        for w in self.layout.widgets.iter().filter(|w| w.at.is_some() && self.layout.widget_on(w, cur_ws, &page_id)) {
            let at = w.at.unwrap();
            let (sw, sh) = w.span(cols);
            let vrow = at.row;
            if vrow + sh > rows {
                continue;
            }
            wrects.push((w.id, [self.geo.x0 + at.col as f32 * cell_w, full_top + vrow as f32 * cell_h, sw as f32 * cell_w, sh as f32 * cell_h]));
        }
        self.widget_rects = wrects.clone();
        // Rows that stopped fitting (top region grew, settings, rotation):
        // pins that still fit never move; the others take free cells, and
        // any that can't go through the confirm sheet.
        let hidden = lay::out_of_bounds(&cells, cols, rows);
        // Landscape is a temporary view of the same layout: never move or
        // unpin anything because fewer rows fit sideways. Widgets running
        // past the bottom are clipped above (never regridded here: Launcher3
        // migrates the grid only when the grid setting changes; an older
        // layout's are fixed once, at load, by `fit_widgets_past_bottom`).
        // Both wait for the portrait grid's stable inputs to hold over two
        // frames (insets settled) and take rows from them, not from this
        // frame (whose top region may hold transient rows); each runs at
        // most once, never per frame.
        let pg = lay::PortraitGrid { width: vw, height: avail - bare_dock_h - lowdown_h, label_h: label_h(), labels: self.layout.home.labels, wordmark_rows: self.layout.home.wordmark_rows as u32 };
        let settled = !landscape && rows > 0 && self.portrait == Some(pg);
        if !landscape && rows > 0 {
            self.portrait = Some(pg);
        }
        // A regrid or fit this frame changed the cells read above: the icon
        // fit below waits for the next frame's fresh view of them.
        let mut changed = false;
        if settled && !self.layout.read_only {
            let cols_now = self.layout.columns;
            let prows = pg.rows(cols_now);
            if let Some(from) = self.layout.regrid_from {
                log::info!("home: deferred column change {from} → {cols_now}, regrid for {prows} portrait rows");
                changed = true;
                self.regrid(cols_now, prows, cx);
            } else if self.layout.stack_placed && self.layout.anchor_top(prows) {
                // One-time: older "fills upward" rows baked into absolute rows.
                log::info!("home: rows anchored to the top ({prows} portrait rows)");
                changed = true;
                self.layout_dirty = true;
            } else if let Some(r) = self.layout.fit_widgets_past_bottom(prows) {
                log::info!("home: one-time fit of widgets past row {prows}: moved to new pages {:?} {:?}, adopted {:?}, orphaned {:?}", r.moved_to_new_page, r.new_pages, r.adopted, r.orphaned);
                if !r.moved_to_new_page.is_empty() {
                    actions::toast("No room for that thang, so it got its own page. Bang!");
                }
                changed = true;
                self.layout_dirty = true;
            }
        }
        if settled && !changed && !hidden.is_empty() && !self.layout.read_only {
            // Fewer rows than the pins use (labels, font scale): free cells
            // first, then the page on the right (or a new one). Never unpins.
            match lay::fit_into(&blocked, cols, rows).map(|mut v| {
                lay::strip_widget_blocks(&mut v);
                v
            }) {
                Ok(fitted) => {
                    log::info!("home: {} pins moved into free cells of {cols}x{rows}", hidden.len());
                    *self.layout.cells_mut(ws) = fitted;
                    self.layout_dirty = true;
                }
                Err(_) => {
                    log::info!("home: {} pins past row {rows}: overflow to the page on the right", hidden.len());
                    self.regrid(self.layout.columns, pg.rows(self.layout.columns), cx);
                }
            }
        }
        let k = self.motion_k(cx);
        // C15 (P4 grid): installs pop in (LAUNCH scale + FADE), removals scale
        // out in their old cell, moved pins FLIP from their old cell. Paging,
        // workspaces and column changes reset without motion (scope).
        let now_c = Instant::now();
        let (kc, rmc) = (self.motion_k_raw(), tang_ui::pill::reduce_motion());
        let scope = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (ws, &page_id, cols, rows).hash(&mut h);
            h.finish()
        };
        let placed: Vec<(Item, (u32, u32))> = cells.iter().map(|c| (c.item.clone(), (c.row, c.col))).collect();
        if self.home_cells.frame(scope, &placed, (cell_w, cell_h), now_c, kc, rmc) {
            self.icons_moving.set(true);
        }
        let mut grid = div().flex().flex_col().px_3();
        for r in 0..used {
            let mut row = div().h(px(cell_h)).flex().items_start();
            for col in 0..cols {
                let el = match cells.iter().find(|c| c.row == r && c.col == col) {
                    Some(c) => {
                        let mut fx = self.home_cells.look(&c.item, now_c, kc, rmc);
                        // Reorder hint / wiggle (widget drag): rides on the FLIP offset.
                        if let Some((sx, sy, ss)) = self.shake.as_ref().and_then(|s| s.look(&c.item, now_c, 0.12 * icon, icon)) {
                            fx.dx += sx;
                            fx.dy += sy;
                            fx.scale *= ss;
                            self.icons_moving.set(true);
                        }
                        // An open folder's glass sits on top: home icons under it fade out.
                        fx.alpha *= 1.0 - self.under_palette(self.geo.x0 + (col as f32 + 0.5) * cell_w, full_top + (r as f32 + 0.5) * cell_h);
                        let el = self.tile(("home", (r * cols + col) as usize), &c.item, lay::Source::Home(lay::Pos { row: r, col }), icon * fx.scale, cell_w, labels, cx);
                        if fx.is_rest() { el } else { div().relative().left(px(fx.dx)).top(px(fx.dy + icon * (1.0 - fx.scale) / 2.0)).opacity(fx.alpha).child(el).into_any_element() }
                    }
                    None => match self.home_cells.leaving_at((r, col), now_c, kc, rmc) {
                        // Removed: drawn fading and shrinking in its old cell (no input).
                        Some((item, fx)) => div().w(px(cell_w)).relative().top(px(icon * (1.0 - fx.scale) / 2.0)).opacity(fx.alpha)
                            .child(self.tile(("home-out", (r * cols + col) as usize), &item, lay::Source::Home(lay::Pos { row: r, col }), icon * fx.scale, cell_w, labels, cx))
                            .child(div().absolute().inset_0().occlude())
                            .into_any_element(),
                        None => div().w(px(cell_w)).into_any_element(),
                    },
                };
                // Follow-through after a committed page release (grid icons only).
                let (fdx, moving) = self.follow_dx(col as usize, cols as usize, vw, k);
                if moving {
                    self.icons_moving.set(true);
                }
                row = row.child(if fdx != 0.0 { div().relative().left(px(fdx)).child(el).into_any_element() } else { el });
            }
            grid = grid.child(self.welcome_wrap(1 + r as usize, row));
        }
        self.welcome_dock_row = 1 + used as usize;
        // Page swipe (motion-polish item 1): the grid slides by page_x; the
        // neighbours ride beside it, drawn only while the page is off rest.
        let off = self.page_offset_px(vw);
        let tracking = self.hpan.lock == Some(pager_view::Axis::H) && self.hpan.start.is_some();
        let mut grid = div().relative().child(grid.relative().left(px(off)));
        if off != 0.0 || tracking {
            for (s, side) in [(tang_core::pager::Swipe::Left, 1.0f32), (tang_core::pager::Swipe::Right, -1.0)] {
                if let Some((id, kind)) = self.page_neighbour(s) {
                    let x = off + side * self.page_dir() * vw;
                    if kind == tang_core::pager::PageKind::Grid {
                        grid = grid.child(div().absolute().bottom_0().left(px(x)).w(px(vw)).child(self.neighbour_grid(&id, cols, rows, cell_w, cell_h, icon)));
                    } else {
                        // C2 (§5.3): a special neighbour (Feed / Recordings) is a
                        // cheap surface card riding page_x, so the incoming page
                        // never pops at the commit point (its rows fill in there).
                        let t = self.themes.active();
                        grid = grid.child(div().absolute().top_0().bottom_0().left(px(x + 12.0)).w(px(vw - 24.0)).rounded(px(20.0))
                            // v2: a raised sheet of the paper.
                            .map(|d| if self.glass_menus() { d.child(feed_view::paper_bump(self.paper_cards.clone(), 24.0)) } else { d.bg(ca(t.surface(), 0xe6)) }));
                    }
                }
            }
        }
        // Dock rows stack upward from the pill: slot 0 is bottom-left.
        let dock_seen = self.dock_painted.clone();
        let mut dock_el = div().relative().child(canvas(|_, _, _| {}, move |b, _, _, _| dock_seen.set(Some(b))).absolute().inset_0()).flex().flex_col_reverse().px(px(if tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) { 12.0 } else { 12.0 })).gap(px(DOCK_GAP)).pt(px(DOCK_PAD_TOP)).pb(px(dock_pad_bottom()));
        // The dock is a small grid: every item keeps its slot (Launcher3 hotseat).
        // Its moves FLIP like home's; rows are fed top-down (visual order).
        let (dipr, drows) = (dock.icons_per_row.max(1), dock.rows.max(1));
        let dock_pitch = dock_icon + DOCK_GAP;
        let dock_scope = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (dipr, drows).hash(&mut h);
            h.finish()
        };
        let dock_placed: Vec<(Item, (u32, u32))> = (0..(dipr * drows) as usize)
            .filter_map(|i| dock.get(i).map(|it| (it.clone(), (drows - 1 - i as u32 / dipr, i as u32 % dipr))))
            .collect();
        if self.dock_cells.frame(dock_scope, &dock_placed, (slot_w, dock_pitch), now_c, kc, rmc) {
            self.icons_moving.set(true);
        }
        // Every dock row keeps a tile's height (icon + shadow) whether its
        // slots are full, empty or mid-exit: the hotseat is a fixed grid on
        // every page (Launcher3), so emptying it never shifts dots or grid.
        let dock_row_h = dock_row_height(dock_icon);
        for r in 0..dock.rows {
            let mut row = div().flex().flex_none().h(px(dock_row_h));
            for k in 0..dock.icons_per_row {
                let idx = (r * dock.icons_per_row + k) as usize;
                let vis = (drows - 1 - r, k);
                row = row.child(match dock.get(idx) {
                    Some(it) => {
                        let mut fx = self.dock_cells.look(it, now_c, kc, rmc);
                        // Under an open folder's glass, dock icons fade too (not the open folder itself).
                        let open_here = matches!(it, Item::Folder(f) if self.folder_open.as_deref() == Some(f.as_str()));
                        if !open_here {
                            let g = self.geo;
                            fx.alpha *= 1.0 - self.under_palette(g.x0 + (k as f32 + 0.5) * g.slot_w, g.dock_bottom - (r as f32 + 0.5) * g.dock_row_h);
                        }
                        let el = self.tile(("dock", idx), it, lay::Source::Dock(idx), dock_icon * fx.scale, slot_w, false, cx);
                        if fx.is_rest() { el } else {
                            self.icons_moving.set(true);
                            div().relative().left(px(fx.dx)).top(px(fx.dy + dock_icon * (1.0 - fx.scale) / 2.0)).opacity(fx.alpha).child(el).into_any_element()
                        }
                    }
                    None => match self.dock_cells.leaving_at(vis, now_c, kc, rmc) {
                        // Removed: fades and shrinks in its old slot (no input).
                        Some((item, fx)) => {
                            self.icons_moving.set(true);
                            div().w(px(slot_w)).relative().top(px(dock_icon * (1.0 - fx.scale) / 2.0)).opacity(fx.alpha)
                                .child(self.tile(("dock-out", idx), &item, lay::Source::Dock(idx), dock_icon * fx.scale, slot_w, false, cx))
                                .child(div().absolute().inset_0().occlude())
                                .into_any_element()
                        }
                        None => div().w(px(slot_w)).into_any_element(),
                    },
                });
            }
            dock_el = dock_el.child(self.welcome_wrap(self.welcome_dock_row, row));
        }
        // Long-press on empty home (tiles claim their own presses first).
        let entity = cx.entity().downgrade();
        let bg_press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let entity = entity.clone();
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !bounds.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let opened = entity.update(cx, |v, cx| {
                        if v.edit_open() || v.menu_open() || v.drag.is_some() || v.drawer_open() || v.home_menu.is_some() || v.rec.open {
                            return false;
                        }
                        // A widget gesture / overlay owns the press: eat it, open nothing.
                        if v.widget_edit.is_some() || v.wdrag.is_some() || v.widget_picker.is_some() || v.pending_widget.is_some() || v.widget_menu.is_some() {
                            return true;
                        }
                        // A press that started on a Tang widget (lowdown, wordmark) whose
                        // own overlay did not claim it still picks that widget up: the
                        // desktop menu never opens over a widget.
                        let p = e.start_position;
                        let (sx, sy): (f32, f32) = (p.x.into(), p.y.into());
                        let hit = v.widget_rects.iter().rev().find(|(id, r)| *id < 0 && sx >= r[0] && sx < r[0] + r[2] && sy >= r[1] && sy < r[1] + r[3]).map(|(id, _)| *id);
                        if let Some(id) = hit {
                            v.widget_long_press(id);
                            if v.widget_edit.is_some() {
                                v.arm_widget_lift(id, e.position);
                            }
                            cx.notify();
                            return true;
                        }
                        v.buzz(actions::Haptic::LongPress);
                        v.home_menu = Some(HomeMenu { at: e.position });
                        // The pill tab opens with the current workspace in view.
                        let cur = v.current_ws();
                        let n = v.layout.workspace_order().iter().position(|&i| i == cur).unwrap_or(0);
                        v.ws_tabs_scroll.set_offset(gpui::Point::default());
                        v.ws_tabs_scroll.scroll_to_item(n);
                        cx.notify();
                        true
                    });
                    if opened {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(bg_press)
            .children({
                // Wordmark row: grows in / closes (GROW) and fades when toggled.
                let lv = self.tog(222, 0, wm_rows > 0).clamp(0.0, 1.0);
                if wm_rows > 0 {
                    self.wm_h_last.set(wm_h);
                }
                let h = self.wm_h_last.get();
                (lv > 0.0).then(|| {
                    let wm = self.wordmark_widget(&t, h, cx);
                    let el = self.welcome_wrap(0, wm);
                    if lv >= 1.0 { el } else { div().h(px(h * lv)).overflow_hidden().opacity(lv).child(el).into_any_element() }
                })
            })
            // Slots for Android widgets: their real Views are laid over these.
            .children(wrects.iter().filter(|(id, _)| self.layout.widgets.iter().any(|w| w.id == *id && w.at.is_none())).map(|(id, r)| {
                // C22: the Android widget's selection ring fades with the widget menu.
                let ring = if self.widget_target == Some(*id) && self.fx.widget_menu.mounted() { self.fx.widget_menu.progress(&self.fx.a).clamp(0.0, 1.0) } else { 0.0 };
                div().h(px(r[3])).flex_none().mx_3().when(ring > 0.0, |d| d.rounded(px(20.0)).border_2().border_color(tang_ui::enter::fade(c(t.accent()), ring))).into_any_element()
            }))
            .child(div().flex_1())
            .child(grid)
            .map(|d| {
                // Page dots replace the swipe-up hint once there are several
                // pages. They float over every page (`dots_pill`): only their room is here.
                if dots {
                    d.child(div().flex_none().h(px(12.0 + dots_room)))
                } else if self.layout.home.swipe_drawer && self.drag.is_none() {
                    // Swipe-up hint just above the top dock row.
                    d.child(div().h(px(12.0)).flex().justify_center().child(chevron(ca(t.text(), 0x8c), true)))
                } else {
                    d
                }
            })
            .child(dock_el)
            // Workspace bar: just under the wordmark, over the grid's top gap.
            .into_any_element()
    }

    /// Resume: play the welcome when the gate allows, else un-pose before
    /// the first paint so rows show at rest with no jump.
    fn arm_welcome(&mut self, cx: &App) {
        let w = &mut self.welcome;
        let facts = tang_core::shell::WelcomeFacts {
            since_launch: w.launched.as_ref().map(|(_, at)| at.elapsed()),
            screen_off_since_launch: w.screen_off_since_launch,
            touch_down: self.touch_down,
            drawer_open: self.drawer.pos > 0.001 || self.drawer.target > 0.0,
            query_empty: self.search.text().is_empty(),
            popup_open: self.menu.is_some() || self.home_menu.is_some() || self.folder_menu.is_some(),
            folder_open: self.folder_open.is_some(),
            edit_mode: self.edit_open(),
            keyboard_shown: self.keyboard,
        };
        let launched = self.welcome.launched.take();
        if self.motion_reduced(cx) || !tang_core::shell::welcome_ok(&facts) {
            self.welcome = Welcome::default();
            return;
        }
        let Some((id, _)) = launched else { return };
        let at = Instant::now() + WELCOME_DELAY;
        let ws = self.current_ws();
        let wiggle = if let Some(c) = self.layout.cells(ws).iter().find(|c| c.item == Item::App(id.clone())) {
            Some(WiggleTarget::Cell(c.row))
        } else if self.layout.ws_dock(self.current_ws()).contains(&Item::App(id.clone())) {
            Some(WiggleTarget::Dock)
        } else {
            self.layout.cells(ws).iter().map(|c| &c.item).chain(self.layout.ws_dock(self.current_ws()).items()).find_map(|it| match it {
                Item::Folder(f) if self.layout.folder(f).is_some_and(|x| x.apps.contains(&id)) => Some(WiggleTarget::Folder(f.clone())),
                _ => None,
            })
        };
        // Special pages rise but get no wiggle.
        let wiggle = wiggle.filter(|_| matches!(self.page_kind(), tang_core::pager::PageKind::Grid));
        let row = match &wiggle {
            Some(WiggleTarget::Cell(r)) => 1 + *r as usize,
            _ => self.welcome_dock_row,
        };
        let land = tang_ui::stagger(at, row.min(tang_ui::icon::motion::STAGGER_CAP)) + WIGGLE_AFTER;
        match &wiggle {
            Some(WiggleTarget::Cell(_)) | Some(WiggleTarget::Dock) => {
                self.icon_moments.entry(id.clone()).or_default().settle = Some(land);
            }
            Some(WiggleTarget::Folder(f)) => {
                self.folder_settle.insert(f.clone(), land);
            }
            None => {}
        }
        log::info!("welcome back: {} → {wiggle:?}", id.0);
        self.welcome = Welcome { posed: true, at: Some(at), wiggle_app: wiggle.as_ref().map(|_| id), wiggle, ..Default::default() };
    }

    /// Welcome row `i` (wordmark 0, grid rows 1…, dock last): (dy, alpha, face scale).
    fn welcome_row(&self, i: usize, k: f32) -> (f32, f32, f32) {
        if !self.welcome.posed {
            return (0.0, 1.0, 1.0);
        }
        let Some(at) = self.welcome.at else {
            return (tang_ui::icon::WELCOME_DROP, tang_ui::icon::WELCOME_ALPHA, tang_ui::icon::WELCOME_FACE);
        };
        let (dy, a, s, moving) = tang_ui::welcome_curve(Instant::now(), tang_ui::stagger(at, i.min(tang_ui::icon::motion::STAGGER_CAP)), k);
        if moving {
            self.icons_moving.set(true);
        }
        (dy, a, s)
    }

    /// A row of home riding the welcome (offset + alpha; faces scale in `tile`).
    fn welcome_wrap(&self, i: usize, el: impl IntoElement) -> AnyElement {
        let (dy, a, _) = self.welcome_row(i, self.welcome_k.get());
        if dy == 0.0 && a >= 1.0 {
            return el.into_any_element();
        }
        div().relative().top(px(dy)).opacity(a).child(el).into_any_element()
    }

    /// Per-tile override for home and dock tiles (welcome face scale).
    fn tile_fx(&self, from: &lay::Source) -> tang_ui::TileFx {
        let i = match from {
            lay::Source::Home(p) => 1 + p.row as usize,
            lay::Source::Dock(_) => self.welcome_dock_row,
            _ => return tang_ui::TileFx::default(),
        };
        let (_, _, s) = self.welcome_row(i, self.welcome_k.get());
        tang_ui::TileFx { face_scale: s, ..Default::default() }
    }

    /// How far (0..1) the open folder's glass covers the point (x, y), window
    /// dp: 1 inside an arc band (with an icon's margin), 0 away from it.
    fn under_palette(&self, x: f32, y: f32) -> f32 {
        if self.folder_open.is_none() || (tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) && gpui_wgpu::emboss::float_ok()) { return 0.0 }
        emboss_proto::palette_cover(&self.palette_lobes.borrow(), x, y)
    }

    /// The welcome burst behind the launched app's tile: (t seconds, moving).
    fn welcome_burst(&self, id: &AppId) -> Option<f32> {
        let at = self.welcome.at?;
        if self.welcome.wiggle_app.as_ref() != Some(id) || matches!(self.welcome.wiggle, Some(WiggleTarget::Folder(_))) {
            return None;
        }
        let land = self.icon_moments.get(id)?.settle?;
        let k = self.welcome_k.get();
        let t = Instant::now().checked_duration_since(land.max(at))?.as_secs_f32() / k.max(1e-3);
        (t < tang_ui::menu::RIPPLE.as_secs_f32()).then_some(t)
    }

    /// A neighbouring grid page drawn beside the shown one during a swipe:
    /// faces only, not interactive (no hit targets, no anchors).
    fn neighbour_grid(&self, page_id: &str, cols: u32, rows: u32, cell_w: f32, cell_h: f32, icon: f32) -> AnyElement {
        let t = self.themes.active();
        let ws = self.current_ws();
        let Some(page) = self.layout.workspaces.get(ws).and_then(|w| w.pages.iter().find(|p| p.id == page_id)) else {
            return div().into_any_element();
        };
        // Its placed widgets show as slots, so icons sharing their rows sit
        // where they will once the page lands.
        // Widgets slide in live (Tang ones drawn here, app ones as native
        // frames one page away): no placeholder slots under them.
        let widgets: Vec<&lay::HostedWidget> = vec![];
        let _ = (ws, page_id);
        let used = rows;
        let mut grid = div().relative().flex().flex_col().px_3();
        for w in &widgets {
            let at = w.at.unwrap();
            let (sw, sh) = w.span(cols);
            if at.row + sh > used || at.col >= cols {
                continue;
            }
            let inset = 4.0;
            grid = grid.child(
                div()
                    .absolute()
                    .left(px(GRID_GUTTER + at.col as f32 * cell_w + inset))
                    .top(px(at.row as f32 * cell_h + inset))
                    .w(px(sw as f32 * cell_w - 2.0 * inset))
                    .h(px(sh as f32 * cell_h - 2.0 * inset))
                    .rounded(px(20.0))
                    .bg(ca(t.surface(), 0x80)),
            );
        }
        for r in 0..used {
            let mut row = div().h(px(cell_h)).flex().items_start();
            for col in 0..cols {
                let face = page.cells.iter().find(|c| c.row == r && c.col == col).map(|c| match &c.item {
                    Item::App(id) => match (self.icons.get(id), self.by_id.get(id)) {
                        (Some((_, image)), _) => img(image.clone()).size(px(icon)).into_any_element(),
                        (None, Some(&i)) => tang_ui::letter_face(t, icon, &self.apps[i].label).into_any_element(),
                        (None, None) => tang_ui::letter_face(t, icon, "?").opacity(0.35).into_any_element(),
                    },
                    _ => tang_ui::icon_fill(div().relative().size(px(icon)), icon, ca(t.surface(), 0xe6)).into_any_element(),
                });
                row = row.child(div().w(px(cell_w)).flex().justify_center().children(face));
            }
            grid = grid.child(row);
        }
        grid.into_any_element()
    }

    /// The wordmark as a widget: long-press for Remove / size.
    fn wordmark_widget(&self, t: &tang_theme::Theme, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity().downgrade();
        let press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let entity = entity.clone();
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !bounds.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let took = entity.update(cx, |v, cx| {
                        if v.widget_edit.is_some() || v.wdrag.is_some() || v.edit_open() || v.menu_open() || v.drag.is_some() || v.drawer_open() || v.home_menu.is_some() || v.widget_menu.is_some() || v.rec.open {
                            return false;
                        }
                        v.buzz(actions::Haptic::LongPress);
                        v.widget_menu = Some(e.position);
                        v.widget_target = None;
                        cx.notify();
                        true
                    });
                    if took {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        // C22 (P8 ring): the selection border fades with the widget menu's presence.
        let wm_ring = if self.editing_wordmark || self.tog(99, 0, self.editing_wordmark) > 0.0 {
            // C10: the wordmark edit ring fades in and out (P8).
            self.tog(99, 0, self.editing_wordmark).clamp(0.0, 1.0)
        } else if self.widget_target.is_none() && self.fx.widget_menu.mounted() {
            self.fx.widget_menu.progress(&self.fx.a).clamp(0.0, 1.0)
        } else {
            0.0
        };
        div()
            .relative()
            .h(px(h))
            .flex_none()
            .when(wm_ring > 0.0, |d| d.rounded(px(20.0)).border_2().border_color(tang_ui::enter::fade(c(t.accent()), wm_ring)))
            .child({
                // C20: a new wordmark text rolls in (P5, sequenced: never two texts at once).
                let (label, l) = self.fx.wordmark.sequenced(&self.fx.a, self.fx.ds());
                let label = if label.is_empty() { self.wordmark_label() } else { label.clone() };
                tang_ui::enter::wrap(div().relative(), &l).child(wordmark(t, h, &label, self.geo_width()))
            })
            .child(press)
            .into_any_element()
    }


    /// Home became visible: fetch once if the weather cache is stale. Scheduling
    /// is `reschedule_jobs` at start. The file read and JNI call run off the UI thread.
    fn weather_on_view(&mut self) {
        use std::sync::atomic::{AtomicI64, Ordering};
        static LAST_ATTEMPT: AtomicI64 = AtomicI64::new(i64::MIN);
        let w = &self.layout.weather;
        if !(w.enabled && w.has_place()) {
            return;
        }
        let refresh_h = w.refresh_h;
        std::thread::spawn(move || {
            let now_s = now() as i64;
            let fetched_at = std::fs::read_to_string(actions::files_dir().join("weather.json"))
                .ok()
                .and_then(|s| tang_core::weather::parse_forecast(&s))
                .map(|f| f.fetched_at);
            let last = LAST_ATTEMPT.load(Ordering::Relaxed);
            if !tang_core::weather::needs_view_fetch(fetched_at, (last != i64::MIN).then_some(last), now_s, refresh_h) {
                return;
            }
            LAST_ATTEMPT.store(now_s, Ordering::Relaxed);
            tang_android_bridge::lowdown::weather_fetch_on_view();
        });
    }

    fn refresh_lowdown(&mut self) {
        if !self.layout.home.lowdown {
            self.lowdown = None;
            self.lowdown_facts = None;
            self.day_sheet = false;
            return;
        }
        self.forecast = if self.layout.weather.enabled {
            std::fs::read_to_string(actions::files_dir().join("weather.json")).ok().and_then(|s| tang_core::weather::parse_forecast(&s))
        } else {
            None
        };
        tang_android_bridge::lowdown::set_descriptions(self.layout.lowdown.descriptions);
        if let Some(mut f) = tang_android_bridge::lowdown::facts() {
            f.weather = self.forecast.as_ref().map(|w| tang_core::weather::lowdown_weather(w, now() as i64));
            // ICS calendars (docs/design/calendars.md): merged in the background,
            // read here; the same event on the device wins.
            let ics = tang_android_bridge::calendar::latest();
            if !ics.is_empty() {
                let n = now() as i64;
                let off = ((f.now.secs - n) as f64 / 900.0).round() as i32 * 900;
                f.event = tang_android_bridge::calendar::pick_next(f.event.take(), tang_core::calendar::next_event(&ics, n, off));
            }
            tang_android_bridge::calendar::refresh_async(actions::files_dir());
            self.lowdown_colour = f.event.as_ref().and_then(|e| e.colour);
            // Phase 9 smarts: resume only reads the cache a smart pass wrote, and leaves a small
            // snapshot of today's events for the next pass (no calendar query in the background).
            let files = actions::files_dir();
            let cache = lowdown_smart_resume(&files, &f, self.layout.home.feed);
            tang_feed::lowdown_smart::drop_dupes(&mut f.day, cache.as_ref());
            let prefs = self.layout.lowdown.clone();
            let cache = cache.filter(|_| prefs.smart);
            let mut s = tang_feed::lowdown_smart::signals(cache.as_ref(), 0);
            s.muted = lowdown_mutes_today(&files, f.now.secs);
            prefs.apply(&mut f, &mut s);
            // Opt-in text (decision 3): in memory only, never stored or logged.
            if prefs.descriptions {
                s.notes = tang_android_bridge::lowdown::notes().iter().filter_map(|(id, d)| tang_core::lowdown::note_of(d).map(|n| (*id, n))).collect();
            }
            if prefs.notifications {
                let apps: Vec<(u32, String)> = tang_android_bridge::events::NOTIFICATIONS.lock().map(|v| v.iter().map(|a| (a.count, a.title.clone())).collect()).unwrap_or_default();
                s.notif_line = tang_core::lowdown::notif_line(&apps, f.event.as_ref(), f.now);
            }
            self.lowdown_cache = cache.clone();
            let t0 = Instant::now();
            // A user ranking script (files/lowdown-script.rhai) re-scores the candidates; any error or
            // overrun → the built-in table for this pass, logged as a count only.
            let src = std::fs::read_to_string(files.join(tang_core::lowdown_script::SCRIPT_FILE)).ok();
            let run = tang_core::lowdown_script::rank_with(src.as_deref(), &f, &s);
            if run.fallback.is_some() {
                self.lowdown_script_fallbacks += 1;
                tang_android_bridge::lowdown::log_rank("script-fallback", 0.0, self.lowdown_script_fallbacks as usize, 0, "fallback");
            }
            let ranked = run.ranked;
            self.lowdown = Some(tang_core::lowdown::compose_ranked(&f, &ranked, &s));
            let us = t0.elapsed().as_micros();
            self.lowdown_schedule_reminder(&f, &prefs);
            self.lowdown_signals = Some(s);
            self.lowdown_top = ranked.first().and_then(tang_core::lowdown::mute_key);
            if let Some(top) = ranked.first() {
                let k = (top.kind, self.lowdown_top.clone());
                if self.lowdown_logged.as_ref() != Some(&k) {
                    tang_android_bridge::lowdown::log_rank(top.kind.name(), top.score, 1, us, "shown");
                    self.lowdown_logged = Some(k);
                }
            }
            self.lowdown_facts = Some(f);
        }
    }

    /// The Lowdown: plain text on the wallpaper under the wordmark, left at
    /// 24 dp; headline (+ inline weather) and one quiet line, each one line
    /// with ellipsis. Only a 1 dp `bg` copy behind the text for legibility.
    /// The lowdown in a `w` × `h` px slot (a placed tang:lowdown widget): the
    /// cell size picks the variant (tang_core::lowdown::fit).
    #[allow(dead_code)] // called by Phase 5 tang:lowdown widget slots
    fn lowdown_view(&self, t: &tang_theme::Theme, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let cols = (w / self.geo.cell_w.max(1.0)).round().max(1.0) as u32;
        let rows = (h / self.geo.cell_h.max(1.0)).round().max(1.0) as u32;
        self.lowdown_view_cells(t, w, h, cols, rows, cx)
    }

    fn lowdown_view_cells(&self, t: &tang_theme::Theme, slot_w: f32, slot_h: f32, cols: u32, rows: u32, cx: &mut Context<Self>) -> AnyElement {
        use tang_core::lowdown::{Glyph as G, Tap};
        let entity = cx.entity().downgrade();
        let press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let entity = entity.clone();
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !bounds.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let took = entity.update(cx, |v, cx| {
                        if v.menu_open() || v.drag.is_some() || v.drawer_open() || v.home_menu.is_some() || v.widget_menu.is_some() || v.lowdown_menu.is_some() || v.widget_edit.is_some() || v.wdrag.is_some() || v.widget_picker.is_some() {
                            return false;
                        }
                        v.buzz(actions::Haptic::LongPress);
                        v.busy_peek = None;
                        v.lowdown_menu = Some(gpui::point(px(24.0), bounds.bottom()));
                        cx.notify();
                        true
                    });
                    if took {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        let tap = |tap: &Tap| -> Option<(i32, i64)> {
            match tap {
                Tap::Calendar => Some((0, 0)),
                Tap::Event(id) => Some((1, *id)),
                Tap::Battery => Some((2, 0)),
                Tap::Alarm => Some((3, 0)),
                Tap::Weather => Some((9, 0)),
                Tap::Reads(id) => Some((10, *id)),
                Tap::None => None,
            }
        };
        let glyph_of = |g: G| lead_glyph(g).unwrap_or(popup::Glyph::Calendar);
        // Legibility on any wallpaper region: a 2 dp halo in the theme's
        // `bg` around the `text` fill (tang_ui::wall_text_pair).
        let (fill, halo) = tang_ui::wall_text_pair(t.text(), t.bg());
        // C19 (P5): every lowdown value rolls when it changes (sequenced).
        let text_el = |id: (&'static str, usize), text: String, ty: Type| {
            let r = self.roll(80, tkey(id), text);
            let text = r.text;
            let mut el = div().id(id).relative().min_w_0().overflow_hidden().ty(ty).whitespace_nowrap().text_ellipsis();
            let offsets = if matches!(ty, Type::H2) { tang_ui::HALO_OFFSETS } else { tang_ui::HALO_OFFSETS_SMALL };
            // Line-2 chips also slide in from the trailing edge while they roll (Phase 9; the
            // roll is already end-state under reduce motion, so the slide is too).
            let slide = if matches!(ty, Type::P) { 16.0 * (1.0 - r.alpha) } else { 0.0 };
            let offsets: &[(f32, f32)] = if tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) { &[] } else { &offsets[..] };
            for &(dx, dy) in offsets {
                el = el.child(div().absolute().w_full().top(px(dy + r.dy)).left(px(dx + slide)).opacity(r.alpha).whitespace_nowrap().text_ellipsis().text_color(c(halo)).child(text.clone()));
            }
            el.child(div().relative().top(px(r.dy)).left(px(slide)).opacity(r.alpha).text_color(c(fill)).child(text))
        };
        // C18: the lowdown's first appearance fades and rises in (P8).
        let first = self.tog(81, 0, self.lowdown.is_some()).clamp(0.0, 1.0);
        let Some(g) = self.lowdown.as_ref().map(|g| {
            // Line 1 room: slot minus the 10 dp side padding (fit_measured
            // takes the ring border and a margin off); H2 strings are measured
            // by the text system, cached per string at this rem size.
            let ts = cx.text_system().clone();
            let rem = f32::from(tang_ui::rem_size()).to_bits();
            let mut memo = self.lowdown_widths.borrow_mut();
            if memo.0 != rem || memo.1.len() > 64 {
                *memo = (rem, HashMap::new());
            }
            // v1 draws the headline on one line at every size.
            tang_core::lowdown::fit_measured_lines(g, cols, rows, slot_w - if tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) { 48.0 } else { 20.0 }, 1, |s| {
                if let Some(&w) = memo.1.get(s) {
                    return w;
                }
                let w = tang_ui::measure_cx(&ts, s, Type::H2);
                memo.1.insert(s.to_owned(), w);
                w
            })
        }) else {
            return div().w(px(slot_w)).h(px(slot_h)).flex_none().into_any_element();
        };
        let mut line1 = div().flex().items_center().gap_2().min_w_0();
        let h = g.headline.clone();
        use tang_core::a11y::{flag as axf, Role as AxRole};
        let ax_flags = |tappable: bool| if tappable { axf::CLICKABLE | axf::LONG_CLICKABLE } else { axf::LONG_CLICKABLE };
        let ax_role = |tappable: bool| if tappable { AxRole::Button } else { AxRole::View };
        // The date line is ~40 dp of H2 text: a 4 dp slop each side (pulled back
        // by negative margins, so nothing moves) gives it a 48 dp hit and node
        // that stops short of line 2's hit (10a audit, 2026-11-30).
        let mut head = div().id("lowdown-head-hit").relative().flex().items_center().gap_2().flex_shrink(1.0).min_w_0().py(px(5.0)).my(px(-5.0))
            // Headline glyph rule (Lowdown v2 logic): none for event kinds; calendar / feed otherwise.
            // motion: static (the glyph follows the headline kind; the text rolls)
            .when_some(h.glyph.and_then(lead_glyph), |d, gl| d.child(div().size(px(18.0)).flex_none().flex().items_center().justify_center().child(glyph_px(18.0, gl, c(t.text())))))
            .child(text_el(("lowdown-head", 0), h.text.clone(), Type::H2))
            .children(self.a11y.mark("lowdown/head", ax_role(true), tang_core::a11y::lowdown(&h.text, false), ax_flags(true)));
        // Phase 9: the brief opens the Day sheet; its rows carry the platform taps.
        let _ = tap(&h.tap);
        head = head.on_click(cx.listener(|v, _, _w, cx| {
            if v.lowdown_facts.is_some() {
                v.day_sheet = true;
                cx.notify();
            }
        }));
        line1 = line1.child(head);
        // C19: the weather segment comes and goes in place (P8).
        let wx = self.tog(82, 0, g.weather.is_some()).clamp(0.0, 1.0);
        let wx_glyph = g.weather.as_ref().map(|w| w.glyph.map_or(popup::Glyph::Cloud, glyph_of));
        if let Some(w) = &g.weather {
            line1 = line1
                .child(div().w(px(1.0)).h(px(18.0)).flex_none().bg(ca(t.text(), 0x80)))
                .child(
                    div().id("lowdown-wx").relative().flex().items_center().gap_2().flex_none().opacity(wx).py(px(5.0)).my(px(-5.0))
                        .children(self.a11y.mark("lowdown/weather", AxRole::Button, tang_core::a11y::lowdown(&w.text, true), ax_flags(true)))
                        // Paper look: the weather icon moves to the card's right edge.
                        .when(!tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed), |d| d.child(div().size(px(16.0)).flex_none().flex().items_center().justify_center().child(glyph_px(16.0, w.glyph.map_or(popup::Glyph::Cloud, glyph_of), c(t.text())))))
                        .child(text_el(("lowdown-weather", 0), w.text.clone(), Type::H2).flex_none())
                        .on_click(cx.listener(|v, _, _w, cx| v.lowdown_tap((9, 0), cx))),
                );
        }
        let mut line2 = div().flex().items_center().gap_4().min_w_0().overflow_hidden();
        // Fit or drop (tang_core::lowdown::pack_chips, one row in v1): the first detail ends in
        // "…" when it is too long; every later one shows whole or not at all — never cut.
        let shown: Vec<usize> = {
            let ts = cx.text_system().clone();
            let mut memo = self.lowdown_widths.borrow_mut();
            let widths: Vec<f32> = g.details.iter().map(|sp| {
                let tw = *memo.1.entry(format!("p\u{1}{}", sp.text)).or_insert_with(|| tang_ui::measure_cx(&ts, &sp.text, Type::P));
                tw.ceil() + 2.0 + if sp.glyph.is_some() { 20.0 } else { 0.0 }
            }).collect();
            tang_core::lowdown::pack_chips(&widths, (slot_w - 20.0).max(0.0), 1, 16.0).into_iter().map(|(i, _)| i).collect()
        };
        for (i, sp) in g.details.iter().enumerate().filter(|(i, _)| shown.contains(i)) {
            // A full 48 dp row: the chip's hit area (spec J), text centred in it.
            let mut item = div().id(("lowdown-d", i)).relative().flex().items_center().gap_1().min_w_0().h(px(48.0))
                .when(Some(&i) == shown.first(), |d| d.flex_shrink(1.0)).when(Some(&i) != shown.first(), |d| d.flex_none())
                .children(self.a11y.mark(format!("lowdown/d/{i}"), ax_role(tap(&sp.tap).is_some()), tang_core::a11y::lowdown(&sp.text, false), ax_flags(tap(&sp.tap).is_some())))
                // motion: static (row glyph is fixed per sheet row; the sheet animates as a whole)
                .when_some(sp.glyph, |d, gl| {
                    // The event's calendar colour rolls with the event (sequenced: old fades out, new fades in).
                    // v1 look: an event detail's calendar glyph wears its calendar's colour; a clash
                    // adds the other calendar's colour as a small dot on the glyph's corner.
                    let (main, second) = match gl { G::Dot(a) => (a, None), G::Dots(a, b) => (a, Some(b)), _ => (None, None) };
                    let (col, a) = match (gl, main) {
                        (G::Dot(_) | G::Dots(..), m) => {
                            let r = self.roll(82, i as u64, m.map(|c| format!("{c:06x}")).unwrap_or_default());
                            (u32::from_str_radix(&r.text, 16).map(gpui::rgb).unwrap_or(c(t.text())), r.alpha)
                        }
                        _ => (c(t.text()), 1.0),
                    };
                    d.child(div().relative().size(px(16.0)).flex_none().flex().items_center().justify_center().opacity(a).child(glyph_px(16.0, glyph_of(gl), col))
                        // motion: static (the clash dot rides the glyph, which fades with the detail)
                        .when_some(second, |d, b| d.child(div().absolute().right(px(-3.0)).bottom(px(-2.0)).size(px(8.0)).rounded(px(4.0)).border_1().border_color(c(t.bg())).bg(b.map(gpui::rgb).unwrap_or(c(t.accent()))))))
                })
                .child(text_el(("lowdown-dt", i), sp.text.clone(), Type::P));
            if let Some(k) = tap(&sp.tap) {
                item = item.on_click(cx.listener(move |v, _, _w, cx| v.lowdown_tap(k, cx)));
            }
            line2 = line2.child(item);
        }
        // C22: the selection ring fades with the lowdown menu's presence.
        let ring = if self.busy_peek.is_none() && self.fx.lowdown_menu.mounted() { self.fx.lowdown_menu.progress(&self.fx.a).clamp(0.0, 1.0) } else { 0.0 };
        let on = ring > 0.0;
        let lv_l2 = self.tog(83, 0, !g.details.is_empty()).clamp(0.0, 1.0);
        // 4×2 and up: a strip of today's timed events (07:00–22:00) in theme roles, a tick at now.
        let strip = (cols >= 4 && rows >= 2).then(|| self.lowdown_facts.as_ref().map(|f| {
            let w = (slot_w - 20.0).max(0.0);
            let (t0, t1) = (7 * 60, 22 * 60);
            let day0 = f.now.secs.div_euclid(86_400) * 86_400;
            let x = |secs: i64| (((secs - day0) / 60).clamp(t0, t1) - t0) as f32 / (t1 - t0) as f32 * w;
            let mut bar = div().id("lowdown-strip").relative().flex_none().w(px(w)).h(px(10.0)).rounded(px(5.0)).bg(ca(t.text(), 0x26))
                .children(self.a11y.mark("lowdown/strip", tang_core::a11y::Role::View, format!("Today's timeline, {} events", day_sheet_rows(f).iter().filter(|e| !e.all_day).count()), 0));
            for (i, e) in day_sheet_rows(f).into_iter().filter(|e| !e.all_day).enumerate() {
                let (a, b) = (x(e.start.secs), x(e.end.map_or(e.start.secs + 1800, |v| v.secs)));
                if b - a < 1.0 { continue }
                bar = bar.child(div().id(("lowdown-strip-b", i)).absolute().top_0().h(px(10.0)).left(px(a)).w(px((b - a).max(4.0))).rounded(px(5.0)).bg(c(t.accent())));
            }
            bar.child(div().absolute().top(px(-3.0)).h(px(16.0)).w(px(2.0)).left(px(x(f.now.secs) - 1.0)).bg(c(t.text())))
        })).flatten();
        if tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) {
            // v2 design (Figma "Lowdown card"): a raised ridge filling the widget's
            // grid cells, the content in a cup inset inside it. Line 1: headline
            // (one line at 4×1, up to two at 4×2) + weather. Line 2: pressed-in chips that
            // wrap (one row at 4×1, two at 4×2): the first chip ends in … when too
            // long, any other fits whole or drops. 4×2: the day bar fills the rest.
            let _ = (&line1, &line2, lv_l2);
            let seen = self.lowdown_painted.clone();
            let ink = c(tang_ui::wall_text_pair(t.text(), t.bg()).0);
            let tall = rows >= 2;
            let dark = t.palette.mode == tang_theme::Mode::Dark;
            let real_glass = emboss_proto::on();
            let avail = (slot_w - 48.0).max(0.0);
            let facts = self.lowdown_facts.as_ref();
            let ev_of = |id: i64| facts.and_then(|f| f.day_events().iter().find(|e| e.id == id));
            // Line 1: a glyph only for a non-event winner (Phase 9 rule).
            // The glyph rule lives in tang_core (headline_glyph): none for event winners.
            let head_glyph = h.glyph.and_then(lead_glyph);
            let mut head = div().id("lowdown-head-hit").relative().flex_1().min_w_0()
                .children(self.a11y.mark("lowdown/head", ax_role(tap(&h.tap).is_some()), tang_core::a11y::lowdown(&h.text, false), ax_flags(tap(&h.tap).is_some())));
            head = head.child(text_el(("lowdown-head", 0), h.text.clone(), Type::H2));
            if let Some(k) = tap(&h.tap) {
                head = head.on_click(cx.listener(move |v, _, _w, cx| v.lowdown_tap(k, cx)));
            }
            let mut l1 = div().flex().items_center().gap(px(8.0)).min_w_0()
                .children(head_glyph.map(|gl| div().size(px(20.0)).flex_none().child(glyph_px(20.0, gl, ink))))
                .child(head);
            if let Some(w) = &g.weather {
                l1 = l1.child(div().id("lowdown-wx").flex().items_center().gap(px(4.0)).flex_none().opacity(wx)
                    .children(self.a11y.mark("lowdown/weather", AxRole::Button, tang_core::a11y::lowdown(&w.text, true), ax_flags(true)))
                    .children(wx_glyph.map(|gl| glyph_px(20.0, gl, c(t.accent()))))
                    .child(text_el(("lowdown-weather", 0), w.text.clone(), Type::H2).flex_none())
                    .on_click(cx.listener(|v, _, _w, cx| v.lowdown_tap((9, 0), cx))));
            }
            // Line 2: lay the chips out by measured width.
            let ts = cx.text_system().clone();
            // Real cells are ~64 dp a row: 4×1 holds the headline only; 4×2 one chip
            // row and the day bar; taller cards get a second row and the hour labels.
            let roomy = slot_h >= 192.0;
            let max_rows = if !tall { 0 } else if roomy { 2 } else { 1 };
            let widths: Vec<f32> = g.details.iter().map(|sp| tang_ui::measure_cx(&ts, &sp.text, Type::P) + 24.0 + if sp.glyph.is_some() { 24.0 } else { 0.0 }).collect();
            let mut layout: Vec<Vec<usize>> = vec![Vec::new(); max_rows];
            for (i, r) in tang_core::lowdown::pack_chips(&widths, avail, max_rows, 8.0) {
                layout[r].push(i);
            }
            let (tint, rim) = if dark { (gpui::hsla(0.08, 0.6, 0.94, 0.12), gpui::hsla(0.08, 0.6, 0.94, 0.28)) } else { (gpui::hsla(0.0, 0.0, 1.0, 0.45), gpui::hsla(0.0, 0.0, 1.0, 0.75)) };
            let mut chips = div().flex().flex_col().gap(px(8.0)).min_w_0();
            for row in layout.iter().filter(|r| !r.is_empty()) {
                let mut r = div().flex().items_center().gap(px(8.0)).min_w_0();
                for &i in row {
                    let sp = &g.details[i];
                    let out = self.paper_cards.clone();
                    let mut chip = div().id(("lowdown-d", i)).relative().flex().items_center().gap(px(8.0)).h(px(32.0)).px(px(12.0)).rounded(px(16.0)).min_w_0()
                        .when(i == row[0], |d| d.flex_shrink(1.0)).when(i != row[0], |d| d.flex_none())
                        .children(self.a11y.mark(format!("lowdown/d/{i}"), ax_role(tap(&sp.tap).is_some()), tang_core::a11y::lowdown(&sp.text, false), ax_flags(tap(&sp.tap).is_some())))
                        .child(canvas(|_, _, _| {}, move |b, _, window, _| {
                            if !real_glass { return }
                            let m = b.intersect(&window.content_mask().bounds);
                            let (w, h): (f32, f32) = (m.size.width.into(), m.size.height.into());
                            // On a raised card a chip is pressed in (r < 0), like the buttons on
                            // every other card; it flattens with its page.
                            if w > 1.0 && h > 1.0 { out.borrow_mut().push(emboss_proto::card([m.origin.x.into(), m.origin.y.into(), w, h, -16.0])) }
                        }).absolute().inset_0());
                    if !real_glass {
                        chip = chip.bg(tint).border(px(1.5)).border_color(rim);
                    }
                    match sp.tap {
                        // Event chips lead with the calendar's colour; a clash shows both.
                        Tap::Event(id) => {
                            let e = ev_of(id);
                            let own = e.and_then(|e| e.colour).or(self.lowdown_colour).map_or(c(t.accent()), |v| gpui::rgb(v));
                            let other = e.filter(|e| !e.all_day).and_then(|e| {
                                let end = e.end.map_or(e.start.secs + 1800, |x| x.secs);
                                facts?.day_events().iter().find(|o| o.id != e.id && !o.all_day && o.start.secs < end && o.end.map_or(o.start.secs + 1800, |x| x.secs) > e.start.secs).and_then(|o| o.colour)
                            });
                            let mut dots = div().flex().flex_none().items_center().child(div().size(px(8.0)).rounded_full().bg(own));
                            if let Some(o) = other {
                                dots = dots.child(div().ml(px(-3.0)).size(px(8.0)).rounded_full().bg(gpui::rgb(o)));
                            }
                            chip = chip.child(dots);
                        }
                        _ => {
                            if let Some(gl) = sp.glyph {
                                chip = chip.child(div().size(px(16.0)).flex_none().child(glyph_px(16.0, glyph_of(gl), ink)));
                            }
                        }
                    }
                    chip = chip.child(text_el(("lowdown-dt", i), sp.text.clone(), Type::P));
                    if let Some(k) = tap(&sp.tap) {
                        chip = chip.on_click(cx.listener(move |v, _, _w, cx| v.lowdown_tap(k, cx)));
                    }
                    r = r.child(chip);
                }
                chips = chips.child(r);
            }
            // 4×2: the day bar: a groove pressed into the card, busy times raised in it.
            let bar = tall.then(|| facts.map(|f| self.day_bar(t, f, avail, roomy, ink.into(), cx))).flatten();
            // A 2-row card on a phone is ~130 dp: headline, chips and bar only just fit, so its
            // spacing tightens rather than letting the card's edge cut the bar off.
            let snug = tall && slot_h < 152.0;
            let (top, foot, gap) = if snug { (8.0, 8.0, 4.0) } else { (if tall { 16.0 } else { 12.0 }, if roomy { 24.0 } else { 12.0 }, 8.0) };
            let cup = div().size_full().px(px(16.0)).pt(px(top)).pb(px(foot)).flex().flex_col().justify_center().gap(px(gap)).overflow_hidden()
                .child(l1)
                .when(max_rows > 0 && !g.details.is_empty(), |d| d.child(chips))
                .children(bar);
            let card = div().relative().size_full().p(px(4.0)).rounded(px(24.0))
                .child(canvas(|_, _, _| {}, move |b, _, _, _| seen.set(Some(b))).absolute().inset_0())
                .child(cup);
            return div()
                .relative()
                .top(px(8.0 * (1.0 - first)))
                .opacity(first)
                .flex_none()
                .w(px(slot_w))
                .h(px(slot_h))
                .p(px(4.0))
                .overflow_hidden()
                .when(on, |d| d.rounded(px(24.0)).border_2().border_color(tang_ui::enter::fade(c(t.accent()), ring)))
                .child(press)
                .child(card)
                .into_any_element();
        }
        div()
            .relative()
            .top(px(8.0 * (1.0 - first)))
            .opacity(first)
            .flex_none()
            .w(px(slot_w))
            .px(px(10.0))
            .h(px(slot_h))
            .overflow_hidden()
            .flex()
            .flex_col()
            .justify_center()
            // The date's hit reaches 5 dp below its text; line 2's 48 dp row starts after it.
            .gap(px(5.0))
            .when(on, |d| d.rounded(px(16.0)).border_2().border_color(tang_ui::enter::fade(c(t.accent()), ring)))
            .child(press)
            .child(line1)
            // C19: line 2 grows in / closes (P4), its text fades with it.
            // v1: one row holds only the headline (core's fit keeps details for v2's taller cells).
            .when(lv_l2 > 0.0 && rows >= 2, |d| d.child(line2.max_h(px(48.0 * lv_l2)).opacity(lv_l2)))
            // Phase 9 4×2: today's timeline under the lines (fades in with the lowdown).
            .children(strip.map(|st| st.opacity(first)))
            .into_any_element()
    }


    /// Swipe down on a bottom sheet closes it (weather details, Icons).
    /// Touch drags arrive as ScrollWheelEvent pans on gpui-mobile: add up
    /// the downward travel of one pan and close past 64 dp.
    fn swipe_to_close<E: InteractiveElement + 'static>(&self, el: E, cx: &mut Context<Self>) -> E {
        el.on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, _w, cx| {
            let dy: f32 = e.delta.pixel_delta(px(16.0)).y.into();
            log::info!("sheet pan: dy={dy:.1} phase={:?} pos={:?} acc={:?}", e.touch_phase, e.position, v.sheet_swipe);
            let acc = v.sheet_swipe.unwrap_or(0.0) + dy;
            if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                v.sheet_swipe = None;
            } else if acc > 64.0 {
                v.sheet_swipe = None;
                // The rest of this pan must not reach home (shade / drawer).
                v.swallow_pan = Some(Instant::now());
                v.weather_details = false;
                v.day_sheet = false;
                v.icon_picker = None;
                cx.notify();
            } else {
                v.sheet_swipe = Some(acc.max(0.0));
            }
            cx.stop_propagation();
        }))
    }

    /// Lowdown taps: platform targets, or the weather sheets (9).
    /// The Lowdown's day bar, `w` wide: a groove pressed into the card, busy times raised
    /// in it in their calendar's colour, a line at now. Tapping a busy time previews it;
    /// anywhere else opens the rest of the day.
    fn day_bar(&self, t: &tang_theme::Theme, f: &tang_core::lowdown::Facts, w: f32, roomy: bool, ink: gpui::Hsla, cx: &mut Context<Self>) -> gpui::Div {
        use tang_core::a11y::{flag as axf, Role as AxRole};
        let day = tang_core::lowdown::DayBar::of(f);
        let paper = emboss_proto::on();
        // Ends of the scale sit inside the groove's round ends.
        const END: f32 = 6.0;
        const GAP: f32 = 3.0;
        let span = (w - END * 2.0).max(1.0);
        let x = |min: i64| END + day.at(min) * span;
        let now = (f.now.secs - f.now.secs.div_euclid(86_400) * 86_400) / 60;
        let peek = if self.fx.lowdown_menu.mounted() { self.fx.lowdown_menu.progress(&self.fx.a).clamp(0.0, 1.0) } else { 0.0 };
        let (out, seen) = (self.paper_cards.clone(), self.day_bar_at.clone());
        let mut track = div().id("lowdown-strip").relative().flex_1().min_h(px(20.0)).max_h(px(40.0)).w(px(w)).rounded(px(10.0))
            .when(!paper, |d| d.bg(ca(t.text(), 0x14)))
            .children(self.a11y.mark("lowdown/strip", AxRole::Button, format!("Today, {} busy times", day.busy.len()), axf::CLICKABLE))
            .child(canvas(|_, _, _| {}, move |b, _, window, _| {
                seen.set(Some(b));
                let m = b.intersect(&window.content_mask().bounds);
                let (w, h): (f32, f32) = (m.size.width.into(), m.size.height.into());
                if paper && w > 1.0 && h > 1.0 { out.borrow_mut().push(emboss_proto::card([m.origin.x.into(), m.origin.y.into(), w, h, -10.0])) }
            }).absolute().inset_0())
            .on_click(cx.listener(|v, e: &gpui::ClickEvent, _w, cx| v.day_bar_tap(e.position().x.into(), cx)));
        // What's gone of the day.
        if now > day.from {
            track = track.child(div().absolute().top_0().bottom_0().left_0().w(px(if now >= day.to { w } else { x(now) })).rounded(px(10.0)).bg(ca(t.text(), 0x12)));
        }
        let hours = [(9i64, "9", "9 AM"), (12, "noon", "12 PM"), (15, "3", "3 PM"), (18, "6", "6 PM"), (21, "9", "9 PM")];
        let free = |m: i64| !day.busy.iter().any(|b| x(b.from) - 12.0 < x(m) && x(b.to) + 12.0 > x(m));
        for (h, short, _) in hours.iter().filter(|h| !roomy && free(h.0 * 60) && (x(h.0 * 60) - x(now)).abs() > 10.0) {
            track = track.child(div().absolute().top_0().bottom_0().left(px(x(h * 60) - 16.0)).w(px(32.0)).flex().items_center().justify_center().ty(Type::Label).text_color(ca(t.text(), 0x99)).child(*short));
        }
        for (i, b) in day.busy.iter().enumerate() {
            let (a, z) = (x(b.from), x(b.to));
            let (a, bw) = if z - a < 10.0 { (((a + z) / 2.0 - 5.0).clamp(END, END + span - 10.0), 10.0) } else { (a, z - a) };
            let on = self.busy_peek.as_ref().is_some_and(|p| p.from == b.from && p.to == b.to);
            let out = self.paper_cards.clone();
            let titles = b.events.iter().map(|e| e.title.as_str()).collect::<Vec<_>>().join(", ");
            let mut pill = div().id(("lowdown-strip-b", i)).absolute().top(px(GAP)).bottom(px(GAP)).left(px(a)).w(px(bw))
                .children(self.a11y.mark(format!("lowdown/busy/{i}"), AxRole::Button, format!("{titles}, {}", tang_core::clock::range(b.events[0].start.secs, b.events[0].start.secs + (b.to - b.from) * 60)), axf::CLICKABLE))
                .child(canvas(|_, _, _| {}, move |b, _, window, _| {
                    let m = b.intersect(&window.content_mask().bounds);
                    let (w, h): (f32, f32) = (m.size.width.into(), m.size.height.into());
                    if !paper || w <= 1.0 || h <= 1.0 { return }
                    let mut c = emboss_proto::card([m.origin.x.into(), m.origin.y.into(), w, h, emboss_proto::BEAD + 7.0]);
                    // Its slope lands on the groove's floor.
                    c[7] = 10.0 / GAP;
                    out.borrow_mut().push(c);
                }).absolute().inset_0());
            let past = b.to <= now;
            for e in &b.events {
                let day0 = f.now.secs.div_euclid(86_400) * 86_400;
                let m = |secs: i64| (secs - day0).div_euclid(60);
                let (ea, ez) = (x(m(e.start.secs)), x(m(e.end.map_or(e.start.secs + 1800, |v| v.secs))));
                let (l, ew) = if b.events.len() == 1 { (0.0, bw) } else { let l = (ea - a).clamp(0.0, (bw - 6.0).max(0.0)); (l, (ez - ea).clamp(6.0, bw - l)) };
                let col: gpui::Hsla = e.colour.map_or(c(t.accent()), |v| gpui::rgb(v)).into();
                pill = pill.child(div().absolute().top_0().bottom_0().left(px(l)).w(px(ew)).rounded(px(7.0)).bg(col.opacity(if past { 0.4 } else { 0.88 }))
                    // Two that overlap stay two.
                    .when(b.events.len() > 1, |d| d.border_1().border_color(c(t.surface()))));
            }
            if on && peek > 0.0 {
                pill = pill.child(div().absolute().top(px(-2.0)).bottom(px(-2.0)).left(px(-2.0)).right(px(-2.0)).rounded(px(9.0)).border_2().border_color(ink.opacity(peek)));
            }
            track = track.child(pill);
        }
        if now >= day.from && now <= day.to {
            track = track.child(div().absolute().top(px(-3.0)).bottom(px(-3.0)).w(px(2.0)).rounded(px(1.0)).left(px(x(now) - 1.0)).bg(ink));
        }
        div().flex_1().min_h_0().flex().flex_col().gap(px(4.0)).child(track)
            .when(roomy, |d| {
                let mut labels = div().relative().flex_none().w(px(w)).h(px(16.0));
                for (h, _, s) in hours {
                    labels = labels.child(div().absolute().top_0().left(px(x(h * 60) - 16.0)).w(px(32.0)).flex().justify_center().ty(Type::Label).text_color(ca(t.text(), 0x99)).child(s));
                }
                d.child(labels).when(day.busy.is_empty(), |d| d.child(div().ty(Type::P).text_color(ca(t.text(), 0xb3)).child("Wide open — no timed thangs")))
            })
    }

    /// A tap at screen `x` on the day bar.
    fn day_bar_tap(&mut self, x: f32, cx: &mut Context<Self>) {
        let (Some(at), Some(f)) = (self.day_bar_at.get(), self.lowdown_facts.as_ref()) else { return };
        let day = tang_core::lowdown::DayBar::of(f);
        let w: f32 = at.size.width.into();
        match day.hit(x - f32::from(at.origin.x) - 6.0, w - 12.0, 14.0) {
            Some(i) => {
                let b = &day.busy[i];
                let mid = f32::from(at.origin.x) + 6.0 + (day.at(b.from) + day.at(b.to)) / 2.0 * (w - 12.0);
                self.busy_peek = Some(b.clone());
                self.lowdown_menu = Some(gpui::point(px(mid), at.origin.y));
            }
            None => self.day_sheet = true,
        }
        cx.notify();
    }

    /// The preview card for a busy time on the day bar, under it (or over it, low on the
    /// screen). `at`: the busy time's middle, the bar's top.
    fn busy_peek_view(&self, at: gpui::Point<gpui::Pixels>, b: &tang_core::lowdown::Busy, vw: f32, vh: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use tang_core::a11y::{flag as axf, Role as AxRole};
        let t = self.themes.active();
        let now = self.lowdown_facts.as_ref().map(|f| f.now).unwrap_or(b.events[0].start);
        let w = 288.0_f32.min(vw - 32.0);
        let bar_h = self.day_bar_at.get().map_or(20.0, |r| f32::from(r.size.height));
        let x = (f32::from(at.x) - w / 2.0).clamp(16.0, (vw - w - 16.0).max(16.0));
        // Roughly how tall it is, to keep it on the screen.
        let guess = 72.0 + b.events.len() as f32 * 104.0;
        let (top, bottom) = (f32::from(at.y), f32::from(at.y) + bar_h);
        let under = bottom + 12.0 + guess < vh - 48.0;
        let mut card = self.menu_card(t).id("busy-peek").absolute().left(px(x)).w(px(w)).py_2().occlude().flex().flex_col()
            .map(|d| if under { d.top(px(bottom + 12.0)) } else { d.bottom(px(vh - top + 12.0)) });
        if b.events.len() > 1 {
            card = card.child(div().px_4().pt_1().ty(Type::Label).text_color(c(t.text_dim())).child(format!("{} events overlap", b.events.len())));
        }
        for (i, e) in b.events.iter().enumerate() {
            let id = e.id;
            let (range, when) = (e.range(), tang_core::lowdown::event_when(e, now));
            let place = e.location.clone().filter(|l| !l.trim().is_empty());
            let line = |s: String| div().ty(Type::Details).text_color(c(t.text())).min_w_0().child(s);
            card = card.child(
                div().id(("busy-ev", i)).px_4().py_2().min_h(px(56.0)).flex().gap_3().active(|d| d.bg(c(popup::muted(t))))
                    .children(self.a11y.mark(format!("busy/ev/{i}"), AxRole::Button, format!("{}, {range}, {when}{}", e.title, place.as_ref().map(|p| format!(", {p}")).unwrap_or_default()), axf::CLICKABLE))
                    .child(div().mt(px(6.0)).size(px(10.0)).flex_none().rounded(px(5.0)).bg(e.colour.map_or(c(t.accent()), gpui::rgb)))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(4.0))
                        .child(div().ty(Type::H4).text_color(c(t.text())).line_clamp(2).child(e.title.clone()))
                        .child(line(range))
                        .child(line(when))
                        // motion: static (the card's content is fixed while it is open; the card animates as a whole)
                        .children(place.map(|p| div().flex().items_center().gap(px(4.0)).min_w_0()
                            .child(div().size(px(14.0)).flex_none().child(glyph_px(14.0, popup::Glyph::Pin, c(t.text()))))
                            .child(line(p).line_clamp(2)))))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        v.lowdown_menu = None;
                        v.lowdown_tap((1, id), cx);
                        cx.notify();
                    })),
            );
        }
        let row = |id: &'static str, g: popup::Glyph, label: &'static str| popup::row(t, id, popup::Row::new(g, label)).relative().children(self.a11y.mark(id, AxRole::Button, label, axf::CLICKABLE));
        let first = b.events[0].id;
        card = card
            // motion: static (as above)
            .when(b.events.len() == 1, |d| d.child(row("busy-open", popup::Glyph::Open, "Open in calendar").on_click(cx.listener(move |v, _, _w, cx| {
                v.lowdown_menu = None;
                v.lowdown_tap((1, first), cx);
                cx.notify();
            }))))
            .child(row("busy-day", popup::Glyph::Calendar, "Rest of today").on_click(cx.listener(|v, _, _w, cx| {
                v.lowdown_menu = None;
                v.day_sheet = true;
                cx.notify();
            })));
        vec![
            div().id("busy-scrim").absolute().inset_0().occlude()
                .children(self.a11y.mark(format!("{}busy-peek", crate::a11y::COVER), AxRole::Button, tang_core::a11y::CLOSE_MENU, axf::DISMISSABLE))
                .when(!self.glass_menus(), |d| d.bg(tang_ui::scrim(t.bg(), 0x8c)))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.lowdown_menu = None;
                    cx.notify();
                }))
                .into_any_element(),
        ].into_iter().chain(self.float_marker()).chain([card.into_any_element()]).collect()
    }

    fn lowdown_tap(&mut self, k: (i32, i64), cx: &mut Context<Self>) {
        if let Some((kind, _)) = &self.lowdown_logged { tang_android_bridge::lowdown::log_rank(kind.name(), 0.0, 1, 0, "tapped") }
        if k.0 == 10 {
            // Smart picks: related reads for event k.1, or the Between pick (0).
            let Some(c) = &self.lowdown_cache else { return };
            let keys = if k.1 == 0 { c.between.iter().cloned().collect() } else { c.related.iter().find(|(id, _)| *id == k.1).map(|(_, v)| v.clone()).unwrap_or_default() };
            if keys.is_empty() { return }
            let title = self.lowdown_facts.as_ref().and_then(|f| f.day_events().iter().find(|e| e.id == k.1).map(|e| e.title.clone()));
            self.feed_show_reads(title.map_or("A read for the gap".into(), |t| format!("Reads for {t}")), keys);
            cx.notify();
        } else if k.0 == 9 {
            if self.forecast.is_some() {
                self.weather_details = true;
            } else {
                self.open_weather_sheet();
            }
            cx.notify();
        } else {
            tang_android_bridge::lowdown::open(k.0, k.1);
        }
    }

    /// Screen-off reminders (off by default): one alarm for the next leave-by or start, rescheduled
    /// only when it changes; cancelled once when the setting goes off.
    fn lowdown_schedule_reminder(&mut self, f: &tang_core::lowdown::Facts, prefs: &tang_core::lowdown::LowdownPrefs) {
        let want = if prefs.screen_off { next_reminder(f, prefs.leave_buffer_min as i64) } else { None };
        if want == self.lowdown_reminder { return }
        match &want {
            Some((at, text)) => tang_android_bridge::lowdown::reminder(*at, text),
            None => tang_android_bridge::lowdown::reminder(0, ""),
        }
        self.lowdown_reminder = want;
    }

    /// The ranking-script editor's "Test on today": the top five kinds and scores (no event text).
    pub(crate) fn lowdown_rank_preview(&self, src: &str) -> Option<Result<String, String>> {
        let (f, s) = (self.lowdown_facts.as_ref()?, self.lowdown_signals.as_ref()?);
        let run = tang_core::lowdown_script::rank_with(Some(src), f, s);
        if let Some(e) = run.fallback { return Some(Err(e.to_string())) }
        Some(Ok(run.ranked.iter().take(5).enumerate().map(|(i, c)| format!("{}. {} · {:.1}", i + 1, c.kind.name(), c.score)).collect::<Vec<_>>().join("\n")))
    }

    /// "Not this thang": mute the shown headline's event (or kind) for the rest of today.
    fn mute_lowdown_top(&mut self) {
        if let (Some(k), Some(f)) = (self.lowdown_top.clone(), self.lowdown_facts.as_ref()) {
            if let Some((kind, _)) = &self.lowdown_logged { tang_android_bridge::lowdown::log_rank(kind.name(), 0.0, 1, 0, "muted") }
            lowdown_mute_add(&actions::files_dir(), f.now.secs, &k);
            self.refresh_lowdown();
        }
    }

    fn open_weather_sheet(&mut self) {
        let draft = self.layout.weather.clone();
        self.weather_details = false;
        self.weather_sheet = Some(WeatherSheet { query: text_input::single(&draft.place, text_input::cap::WEATHER), draft, editing: false, places: vec![], status: None });
    }

    /// Resolve a typed city to coordinates once (the name goes to the
    /// geocoder; the forecast only ever gets coordinates).
    fn geocode(&mut self, q: String, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move { tang_core::weather::parse_places(&tang_android_bridge::lowdown::geocode(&q)) });
        cx.spawn(async move |this, cx| {
            let places = task.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(ws) = v.weather_sheet.as_mut() {
                    match places.first() {
                        Some(p) => {
                            ws.draft.place = p.name.clone();
                            ws.draft.lat = p.lat;
                            ws.draft.lon = p.lon;
                            ws.query.set_text(&p.name);
                            ws.status = None;
                        }
                        None => ws.status = Some("Who the what? Check the spelling, or try a town next door."),
                    }
                    ws.places = places.into_iter().take(4).collect();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_weather(&mut self, prefs: tang_core::weather::WeatherPrefs, cx: &mut Context<Self>) {
        let on = prefs.enabled && prefs.has_place();
        tang_android_bridge::lowdown::configure_weather(on, &tang_core::weather::forecast_url(&prefs), prefs.refresh_h);
        self.layout.weather = prefs;
        self.save_layout(cx);
        self.refresh_lowdown();
    }

    /// Weather opt-in / settings sheet (design p6_weather_optin).
    fn weather_sheet_view(&self, vw: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use tang_core::weather::{Units, REFRESH_CHOICES};
        let Some(ws) = &self.weather_sheet else { return vec![] };
        let t = self.themes.active();
        let was_on = self.layout.weather.enabled;
        let row = |id: &'static str, label: &'static str, value: AnyElement, sub: &'static str| {
            let spoken = if sub.is_empty() { label.to_string() } else { format!("{label}, {sub}") };
            div().id(id).relative().children(self.a11y.mark(id, tang_core::a11y::Role::Button, spoken, tang_core::a11y::flag::CLICKABLE)).min_h(px(48.0)).px_5().py_2().flex().flex_col().gap_1().active(|d| d.bg(c(popup::muted(t))))
                .child(
                    div().flex().items_center().gap_3()
                        .child(div().flex_1().ty(Type::H4).text_color(c(t.text())).child(label))
                        .child(
                            div().max_w(px(192.0)).h(px(32.0)).px_3().rounded(px(16.0)).map(|d| if tang_ui::skin::on() { d.relative().child(tang_ui::skin::piece(16.0, tang_ui::skin::Kind::Raised)) } else { d.bg(c(popup::muted(t))) }).flex().items_center()
                                .overflow_hidden().whitespace_nowrap().text_ellipsis()
                                .ty(Type::P).text_color(c(t.text())).child(value),
                        ),
                )
                // motion: static (row subtitle is fixed per row)
                .when(!sub.is_empty(), |d| d.child(div().ty(Type::Details).text_color(c(t.text_dim())).child(sub)))
        };
        let loc_value: AnyElement = if ws.editing {
            self.text_field_el("ws-loc-field", FocusedField::WeatherLocation, &tang_ui::text_field::TextFieldStyle::from_theme(t), "Where ya at?", cx)
        } else if ws.draft.has_place() { div().child(ws.draft.place.clone()).into_any_element() } else { div().child("Where ya at?").into_any_element() };
        let ready = ws.draft.has_place();
        let w = (vw - 32.0).min(480.0);
        let mut card = tang_ui::card(t)
            .id("weather-sheet")
            .absolute()
            .left(px((vw - w) / 2.0))
            .top(px(96.0))
            .w(px(w))
            .py_4()
            .occlude()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div().px_5().flex().items_center().gap_3()
                    .child(div().size(px(32.0)).flex().items_center().justify_center().child(glyph_px(32.0, popup::Glyph::Cloud, c(t.accent()))))
                    .child(div().ty(Type::H3).text_color(c(t.text())).child("Weather in the Lowdown")),
            )
            .child(div().px_5().pb_2().ty(Type::P).text_color(c(t.text_dim())).child("Off till you say so. No GPS, no account, no tracking."))
            .child(row("ws-loc", "Location", loc_value, "Your city stays on this phone. Only its coordinates go out.").on_click(cx.listener(|v, _, _w, cx| {
                if !v.weather_sheet.as_ref().is_some_and(|w| w.editing) {
                    v.weather_focus();
                }
                cx.notify();
            })));
        // Forms must submit with a button too, not only the ✓ key.
        // Grows in / folds away with the editing state (nothing pops).
        let lv = self.tog(84, 0, ws.editing).clamp(0.0, 1.0);
        if lv > 0.0 {
            card = card.child(
                div().id("ws-lookup-wrap").max_h(px(56.0 * lv)).overflow_hidden().opacity(lv).mx_5().mt_1().child(self.btn(tang_ui::button("ws-lookup", "Look it up"), false)
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.weather_submit(cx);
                        cx.notify();
                    }))),
            );
        }
        if let Some(st) = ws.status {
            card = card.child(div().px_5().ty(Type::Details).text_color(c(t.accent())).child(st));
        }
        if ws.places.len() > 1 && !ws.editing {
            for (i, p) in ws.places.iter().enumerate() {
                let on = p.name == ws.draft.place;
                let p2 = p.clone();
                card = card.child(
                    div().id(("ws-place", i)).relative().children(self.a11y.mark(format!("ws-place/{i}"), tang_core::a11y::Role::Button, p.name.clone(), tang_core::a11y::flag::CLICKABLE | if on { tang_core::a11y::flag::SELECTED } else { 0 })).px_5().h(px(48.0)).flex().items_center().active(|d| d.bg(c(popup::muted(t))))
                        .ty(Type::P).text_color(c(if on { t.accent() } else { t.text_dim() }))
                        .overflow_hidden().whitespace_nowrap().text_ellipsis()
                        .child(p.name.clone())
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            if let Some(ws) = v.weather_sheet.as_mut() {
                                ws.draft.place = p2.name.clone();
                                ws.draft.lat = p2.lat;
                                ws.draft.lon = p2.lon;
                            }
                            cx.notify();
                        })),
                );
            }
        }
        card = card
            .child(row("ws-provider", "Provider", div().child("Open-Meteo").into_any_element(), "Keyless open API. Sends lat, lon, units. Nothang that's you."))
            .child(row("ws-refresh", "Refresh", div().child(format!("Every {} h, unmetered", ws.draft.refresh_h)).into_any_element(), "Only while chargin' on unmetered. Never wakes your phone.").on_click(cx.listener(|v, _, _w, cx| {
                if let Some(ws) = v.weather_sheet.as_mut() {
                    let i = REFRESH_CHOICES.iter().position(|h| *h == ws.draft.refresh_h).map_or(0, |i| (i + 1) % REFRESH_CHOICES.len());
                    ws.draft.refresh_h = REFRESH_CHOICES[i];
                }
                cx.notify();
            })))
            .child(row("ws-units", "Units", div().child(ws.draft.units.label()).into_any_element(), "").on_click(cx.listener(|v, _, _w, cx| {
                if let Some(ws) = v.weather_sheet.as_mut() {
                    ws.draft.units = if ws.draft.units == Units::Celsius { Units::Fahrenheit } else { Units::Celsius };
                }
                cx.notify();
            })))
            .child(
                tang_ui::button_pair().px_5().pt_3()
                    .child(
                        self.btn(tang_ui::button("ws-cancel", if was_on { "Turn weather off" } else { "Not now" }).outlined().split(), false)
                            .on_click(cx.listener(move |v, _, _w, cx| {
                                v.weather_sheet = None;
                                v.blur_field();
                                if was_on {
                                    let mut p = v.layout.weather.clone();
                                    p.enabled = false;
                                    v.set_weather(p, cx);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        self.btn(tang_ui::button("ws-on", if was_on { "Save" } else { "Turn on" }).split().disabled(!ready), !ready)
                            .on_click(cx.listener(|v, _, _w, cx| {
                                let Some(ws) = v.weather_sheet.as_ref() else { return };
                                if !ws.draft.has_place() {
                                    return;
                                }
                                let mut p = ws.draft.clone();
                                p.enabled = true;
                                v.weather_sheet = None;
                                v.blur_field();
                                v.set_weather(p, cx);
                                cx.notify();
                            })),
                    ),
            );
        vec![
            div()
                .id("weather-sheet-scrim")
                .absolute()
                .inset_0()
                .children(self.a11y.mark(format!("{}weather", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_SHEET, tang_core::a11y::flag::DISMISSABLE))
                .occlude()
                .bg(tang_ui::scrim(t.bg(), 0x80))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.weather_sheet = None;
                    v.blur_field();
                    cx.notify();
                }))
                .into_any_element(),
            card.into_any_element(),
        ]
    }

    /// Weather details (design p6_weather_sheet): bottom sheet with current
    /// conditions, a 6-hour strip, app / settings rows and the update age.
    /// Phase 9 Day sheet: the rest of today (each event opens in the calendar), the next
    /// alarm and the hourly weather. Same bottom-sheet shape and motion as weather details.
    fn day_sheet_view(&self, vw: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.day_sheet {
            return vec![];
        }
        let Some(f) = &self.lowdown_facts else { return vec![] };
        let t = self.themes.active();
        let dm = |ty: Type, col: tang_theme::Rgb, s: String| div().ty(ty).text_color(c(col)).child(s);
        let rows = day_sheet_rows(f);
        let reads = |id: i64| self.lowdown_cache.as_ref().filter(|_| self.layout.lowdown.smart).and_then(|c| c.related.iter().find(|(e, _)| *e == id).map(|(_, v)| v.len()));
        let row = |i: usize, e: &tang_core::lowdown::Event| {
            let id = e.id;
            let when = e.range();
            let sub = match &e.location { Some(l) if !l.is_empty() => format!("{when} · {l}"), _ => when };
            let dot = e.colour.map_or(c(t.text_dim()), gpui::rgb);
            div().id(("day-ev", i)).px_5().min_h(px(56.0)).flex().items_center().gap_3().active(|d| d.bg(c(popup::muted(t))))
                .children(self.a11y.mark(format!("day/ev/{i}"), tang_core::a11y::Role::Button, format!("{}, {sub}", e.title), tang_core::a11y::flag::CLICKABLE))
                .child(div().size(px(10.0)).flex_none().rounded(px(5.0)).border_1().border_color(c(t.text_dim())).bg(dot))
                .child(div().flex_1().min_w_0().flex().flex_col()
                    .child(div().ty(Type::H4).text_color(c(t.text())).whitespace_nowrap().text_ellipsis().child(e.title.clone()))
                    .child(dm(Type::Details, t.text_dim(), sub)))
                // Smart picks: related reads for this event open the feed's filter card.
                // motion: static (row content is fixed while the sheet is open; the sheet animates as a whole)
                .when_some(reads(id).filter(|n| *n > 0), |d, n| d.child(
                    div().id(("day-reads", i)).flex_none().h(px(36.0)).px_3().rounded(px(18.0)).border_1().border_color(c(t.text_dim())).flex().items_center()
                        .children(self.a11y.mark(format!("day/reads/{i}"), tang_core::a11y::Role::Button, format!("{n} reads for {}", e.title), tang_core::a11y::flag::CLICKABLE))
                        .child(dm(Type::Details, t.text(), format!("{n} {}", if n == 1 { "read" } else { "reads" })))
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            cx.stop_propagation();
                            v.day_sheet = false;
                            v.lowdown_tap((10, id), cx);
                        }))))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    v.day_sheet = false;
                    tang_android_bridge::lowdown::open(1, id);
                    cx.notify();
                }))
        };
        let mut sheet = div()
            .id("day-sheet")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .occlude()
            .map(|d| tang_ui::sheet_face(t, d))
            .pb_8()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().pt_2().flex().justify_center().child(div().w(px(32.0)).h(px(4.0)).rounded(px(2.0)).bg(c(t.text_dim()))))
            .child(div().px_5().pt_2().pb_1().ty(Type::H2).text_color(c(t.text())).child(f.date_long.clone()));
        if rows.is_empty() {
            sheet = sheet.child(div().px_5().h(px(56.0)).flex().items_center().child(dm(Type::P, t.text_dim(), "Nothing left today. Easy thang.".into())));
        }
        for (i, e) in rows.iter().enumerate() {
            sheet = sheet.child(row(i, e));
        }
        if let Some((at_i, at)) = &f.alarm {
            let at = tang_core::lowdown::alarm_text(*at_i, at);
            sheet = sheet.child(
                div().id("day-alarm").px_5().h(px(56.0)).flex().items_center().gap_3().active(|d| d.bg(c(popup::muted(t))))
                    .children(self.a11y.mark("day/alarm", tang_core::a11y::Role::Button, at.clone(), tang_core::a11y::flag::CLICKABLE))
                    .child(div().size(px(16.0)).flex_none().flex().items_center().justify_center().child(glyph_px(16.0, popup::Glyph::Alarm, c(t.text()))))
                    .child(div().flex_1().ty(Type::H4).text_color(c(t.text())).child(at.clone()))
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.day_sheet = false;
                        tang_android_bridge::lowdown::open(3, 0);
                        cx.notify();
                    })),
            );
        }
        if let Some(w) = &self.forecast {
            let cell_w = ((vw - 48.0) / 6.0).floor();
            sheet = sheet.child(
                div().id("day-weather").px_4().pt_2().flex()
                    .children(self.a11y.mark("day/weather", tang_core::a11y::Role::Button, "Weather details".to_owned(), tang_core::a11y::flag::CLICKABLE))
                    .children(w.hours.iter().map(|h| {
                        div().w(px(cell_w)).py_2().flex().flex_col().items_center().gap_1()
                            .child(dm(Type::Details, t.text_dim(), h.label.clone()))
                            .child(div().size(px(16.0)).flex().items_center().justify_center().child(glyph_px(16.0, popup::weather_glyph(h.glyph), c(t.text()))))
                            .child(div().font_family("Righteous").text_size(tang_ui::rem(16.0)).text_color(c(t.text())).child(tang_core::weather::deg(h.temp)))
                    }))
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.day_sheet = false;
                        v.weather_details = true;
                        cx.notify();
                    })),
            );
        }
        vec![
            div()
                .id("day-sheet-scrim")
                .children(self.a11y.mark(format!("{}day-sheet", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_SHEET, tang_core::a11y::flag::DISMISSABLE))
                .absolute()
                .inset_0()
                .occlude()
                .bg(tang_ui::scrim(t.bg(), 0x8c))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.day_sheet = false;
                    cx.notify();
                }))
                .into_any_element(),
            self.swipe_to_close(sheet, cx).into_any_element(),
        ]
    }

    fn weather_details_view(&self, vw: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use tang_core::weather as wx;
        if !self.weather_details {
            return vec![];
        }
        let Some(f) = &self.forecast else { return vec![] };
        let t = self.themes.active();
        let dm = |ty: Type, col: tang_theme::Rgb, s: String| div().ty(ty).text_color(c(col)).child(s);
        let h4 = |s: String| div().ty(Type::H4).text_color(c(t.text())).child(s);
        let cell_w = ((vw - 48.0) / 6.0).floor();
        let strip = div().px_4().flex().children(f.hours.iter().enumerate().map(|(i, h)| {
            div().w(px(cell_w)).py_2().flex().flex_col().items_center().gap_1()
                .when(i == 0, |d| if tang_ui::skin::on() { d.relative().rounded(px(12.0)).child(tang_ui::skin::piece(12.0, tang_ui::skin::Kind::Well)) } else { d.rounded(px(12.0)).bg(c(popup::muted(t))) })
                // C28 (P5): each hour's label and temperature roll on a refresh.
                .child(self.rolled(100, i as u64, &h.label).ty(Type::Details).text_color(c(t.text_dim())))
                .child(div().size(px(16.0)).flex().items_center().justify_center().child(glyph_px(16.0, popup::weather_glyph(h.glyph), c(t.text()))))
                .child(div().font_family("Righteous").text_size(tang_ui::rem(16.0)).text_color(c(t.text())).child(self.rolled(101, i as u64, &wx::deg(h.temp))))
        }));
        let link = |id: &'static str, title: &'static str, sub: String| {
            div().id(id).px_5().h(px(48.0)).flex().items_center().gap_3().active(|d| d.bg(c(popup::muted(t))))
                .child(div().flex_1().flex().flex_col().child(h4(title.into())).child(dm(Type::Details, t.text_dim(), sub)))
                .child(div().text_color(c(t.text_dim())).child("›"))
        };
        let p = &self.layout.weather;
        let sheet = div()
            .id("weather-details")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .occlude()
            .map(|d| tang_ui::sheet_face(t, d))
            .pb_8()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().pt_2().flex().justify_center().child(div().w(px(32.0)).h(px(4.0)).rounded(px(2.0)).bg(c(t.text_dim()))))
            .child(
                div().px_5().pt_2().flex().items_center().gap_3()
                    .child(div().size(px(32.0)).flex().items_center().justify_center().child(glyph_px(32.0, popup::weather_glyph(wx::glyph_for(f.code)), c(t.text()))))
                    .child(self.rolled(103, 0, &wx::deg(f.temp)).ty(Type::H1).text_color(c(t.text())))
                    .child(h4(wx::condition(f.code).into())),
            )
            .child(div().px_5().child(self.rolled(102, 0, format!("Feels like {} · High {} · Low {}", wx::deg(f.feels), wx::deg(f.high), wx::deg(f.low))).ty(Type::P).text_color(c(t.text_dim()))))
            .child(strip)
            .child(link("wd-app", "Open weather app", "Your weather thang".into()).on_click(cx.listener(|v, _, _w, cx| {
                v.weather_details = false;
                tang_android_bridge::lowdown::open_weather_app();
                cx.notify();
            })))
            .child(link("wd-settings", "Settings", format!("{} · Open-Meteo · every {} h", p.place, p.refresh_h)).on_click(cx.listener(|v, _, _w, cx| {
                v.open_weather_sheet();
                cx.notify();
            })))
            .child(div().px_5().child(dm(Type::Details, t.text_dim(), format!("{} · Open-Meteo", wx::updated(f, now() as i64)))));
        vec![
            div()
                .id("weather-details-scrim")
                .children(self.a11y.mark(format!("{}weather-details", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_SHEET, tang_core::a11y::flag::DISMISSABLE))
                .absolute()
                .inset_0()
                .occlude()
                .bg(tang_ui::scrim(t.bg(), 0x8c))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.weather_details = false;
                    cx.notify();
                }))
                .into_any_element(),
            self.swipe_to_close(sheet, cx).into_any_element(),
        ]
    }


    /// Send the icon style (and, for tinted, the theme's colours) to the
    /// renderer when it changes; icons redraw (the cache key includes it).
    fn sync_icon_style(&mut self) {
        if self.theme_stage.is_some() {
            return;
        }
        let t = self.themes.active();
        let style = self.icon_style_str();
        // Colours matter for tinted and for packs (tile + tinted fallback);
        // while a themed switch cross-fades, keep what's applied.
        if self.bundles.slide_from.is_some() && self.icon_style_applied.as_ref().is_some_and(|a| a.0 == style) {
            return;
        }
        let (acc, sur, bg) = if style != "original" { (0xff00_0000 | t.accent().0, 0xff00_0000 | t.surface().0, 0xff00_0000 | t.bg().0) } else { (0, 0, 0) };
        let want = (style.clone(), acc, sur, bg);
        if self.icon_style_applied.as_ref() == Some(&want) {
            return;
        }
        let pack_changed = self.icon_style_applied.as_ref().map(|a| &a.0) != Some(&style);
        actions::set_icon_style(&want.0, want.1, want.2, want.3);
        if pack_changed {
            self.pack_covers = match tang_core::icon_pack::pack_id(&style) {
                Some(p) => tang_core::icon_pack::components(&actions::icon_pack_components(p)),
                None => Default::default(),
            };
        }
        self.icon_style_applied = Some(want);
        self.icons.clear();
        self.card_icons.borrow_mut().clear();
        self.last_icon_query = None;
        self.drawer_icons_requested = false;
        self.rebuild(false);
    }

    fn open_icon_picker(&mut self, cx: &mut Context<Self>) {
        self.icon_picker = Some(IconPicker { packs: vec![], mono: (0, 0), loading: true });
        let apps: Vec<(String, String)> = self.raw.iter().filter(|r| r.primary).map(|r| (r.pkg.clone(), r.cls.clone())).collect();
        let task = cx.background_executor().spawn(async move {
            let packs = actions::icon_packs()
                .into_iter()
                .map(|(p, l)| {
                    let comps = tang_core::icon_pack::components(&actions::icon_pack_components(&p));
                    let (n, t) = tang_core::icon_pack::coverage(&comps, apps.iter().map(|(a, b)| (a.as_str(), b.as_str())));
                    (p, l, n, t)
                })
                .collect::<Vec<_>>();
            (packs, actions::monochrome_share())
        });
        cx.spawn(async move |this, cx| {
            let (packs, mono) = task.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(p) = v.icon_picker.as_mut() {
                    *p = IconPicker { packs, mono, loading: false };
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Icons picker (design p6_pack_picker): bottom sheet, one row per style
    /// with a 3-icon preview and a one-line description; packs show a
    /// coverage bar; the selected row is outlined in accent. Applies at once.
    fn icon_picker_view(&self, vw: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(pk) = &self.icon_picker else { return vec![] };
        let t = self.themes.active();
        let cur_s = self.icon_style_str();
        let cur = cur_s.as_str();
        // Preview: the first three home apps as they look now (selected row),
        // letter tiles for the others.
        // The first three apps as they read on screen (grid page, row, col).
        let mut cells: Vec<&lay::Cell> = self.layout.cells(self.layout.default_workspace()).iter().collect();
        cells.sort_by_key(|c| (c.row, c.col));
        let home_ids: Vec<AppId> = cells
            .into_iter()
            .filter_map(|c| if let Item::App(id) = &c.item { Some(id.clone()) } else { None })
            .take(3)
            .collect();
        let preview = |selected: bool| {
            div().flex().gap_2().children(home_ids.iter().map(|id| {
                let label = self.by_id.get(id).map(|&i| self.apps[i].label.clone()).unwrap_or_default();
                match self.icons.get(id).filter(|_| selected) {
                    Some((_, im)) => img(im.clone()).size(px(24.0)).into_any_element(),
                    None => tang_ui::letter_face(t, 28.0, &label).into_any_element(),
                }
            }))
        };
        let row = |id: (&'static str, usize), style: String, name: String, desc: String, cov: Option<(usize, usize)>| {
            let sel = style == cur;
            let bar_w = (vw - 32.0 - 150.0 - 16.0).max(40.0);
            div()
                .id(id)
                .mx_4()
                .p_3()
                .rounded(px(16.0))
                .relative()
                .map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(16.0, if sel { tang_ui::skin::Kind::Well } else { tang_ui::skin::Kind::Raised })) } else { d.bg(c(if sel { popup::muted(t) } else { t.bg() })).border_2().border_color(c(if sel { t.accent() } else { popup::muted(t) })) })
                .flex()
                .items_center()
                .gap_3()
                .child(div().w(px(96.0)).flex_none().child(preview(sel)))
                .child(
                    div().flex_1().min_w_0().flex().flex_col().gap_1()
                        .child(div().ty(Type::H4).text_color(c(t.text())).child(name.clone()))
                        .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(desc))
                        // B8: the coverage bar fades in when its count arrives.
                        .when_some(cov.map(|c| (c, self.appear_lv(224, tkey(&name)))), |d, ((n, tot), lv)| {
                            let d = d.opacity(lv);
                            let f = if tot == 0 { 0.0 } else { n as f32 / tot as f32 };
                            d.child(div().w(px(bar_w)).h(px(4.0)).rounded(px(2.0)).bg(c(popup::muted(t))).child(div().w(px(bar_w * f)).h_full().rounded(px(2.0)).bg(c(t.accent()))))
                        }),
                )
                .on_click(cx.listener(move |v, _, _w, cx| {
                    // Icon style belongs to the theme bundle in effect.
                    v.set_bundle_icon_style(&style);
                    v.save_state(cx);
                    cx.notify();
                }))
        };
        let mono = if pk.mono.1 == 0 { "Monochrome layer in the theme accent".to_string() } else { format!("One-color layer in your theme's twang · {} % have one", pk.mono.0 * 100 / pk.mono.1) };
        let mut sheet = div()
            .id("icon-picker")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .occlude()
            .map(|d| tang_ui::sheet_face(t, d))
            .pb_8()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().pt_2().flex().justify_center().child(div().w(px(32.0)).h(px(4.0)).rounded(px(2.0)).bg(c(t.text_dim()))))
            .child(div().px_5().ty(Type::H2).text_color(c(t.text())).child("Icon style"))
            .child(row(("ip", 0), "original".into(), "Original".into(), "Icons as they came".into(), None))
            .child(row(("ip", 1), "tinted".into(), "Tinted".into(), mono, None));
        for (i, (p, l, n, tot)) in pk.packs.iter().enumerate() {
            sheet = sheet.child(row(("ip-pack", i), format!("pack:{p}"), l.clone(), format!("Icon pack · dresses {n} / {tot} apps"), Some((*n, *tot))));
        }
        if pk.loading {
            sheet = sheet.child(div().px_5().ty(Type::Details).text_color(c(t.text_dim())).child("Looking for icon packs…"));
        }
        sheet = sheet.child(div().px_5().ty(Type::Details).text_color(c(t.text_dim()))
            .child("Packs = installed apps with an ADW/Nova appfilter. Any app a pack skips gets Tinted."));
        vec![
            div()
                .id("icon-picker-scrim")
                .children(self.a11y.mark(format!("{}icon-picker", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_SHEET, tang_core::a11y::flag::DISMISSABLE))
                .absolute()
                .inset_0()
                .occlude()
                .bg(tang_ui::scrim(t.bg(), 0x73))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.icon_picker = None;
                    cx.notify();
                }))
                .into_any_element(),
            self.swipe_to_close(sheet, cx).into_any_element(),
        ]
    }

    fn lowdown_menu_view(&self, vw: f32, vh: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(at) = self.lowdown_menu else { return vec![] };
        if let Some(b) = &self.busy_peek { return self.busy_peek_view(at, b, vw, vh, cx) }
        let t = self.themes.active();
        let w = 230.0_f32.min(vw - 48.0);
        let (x, y) = (f32::from(at.x), f32::from(at.y) + 18.0);
        let row = |id: &'static str, g: popup::Glyph, label: &'static str, accent: bool| {
            let col = if accent { t.accent() } else { t.text() };
            div().id(id).h(px(36.0)).px(px(12.0)).flex().items_center().gap(px(10.0)).active(|d| d.bg(c(popup::muted(t))))
                .child(div().size(px(20.0)).flex_none().flex().items_center().justify_center().child(glyph_px(20.0, g, c(col))))
                .child(div().text_color(c(col)).child(label))
        };
        vec![
            div()
                .id("lowdown-menu-scrim")
                .children(self.a11y.mark(format!("{}lowdown-menu", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_MENU, tang_core::a11y::flag::DISMISSABLE))
                .absolute()
                .inset_0()
                .occlude()
                .when(!self.glass_menus(), |d| d.bg(tang_ui::scrim(t.bg(), 0x8c)))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.lowdown_menu = None;
                    cx.notify();
                }))
                .into_any_element(),
        ].into_iter().chain(self.float_marker()).chain([
            self.menu_card(t)
                .id("lowdown-menu")
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .py_2()
                .occlude()
                .flex()
                .flex_col()
                .child(div().px(px(12.0)).pb_1().ty(Type::Label).text_color(c(t.text_dim())).child("The Lowdown"))
                // motion: static (menu rows fixed while the menu is open; the menu animates as a whole)
                .when(self.lowdown_top.is_some(), |d| d.child(row("gm-mute", popup::Glyph::Close, "Not this thang", false).on_click(cx.listener(|v, _, _w, cx| {
                    v.lowdown_menu = None;
                    v.mute_lowdown_top();
                    cx.notify();
                }))))
                .child(row("gm-settings", popup::Glyph::Calendar, "Settings", false).on_click(cx.listener(|v, _, _w, cx| {
                    v.lowdown_menu = None;
                    v.open_settings(Some(tang_core::tang_settings::Section::Lowdown));
                    cx.notify();
                })))
                .child(row("gm-weather", popup::Glyph::Cloud, "Weather…", false).on_click(cx.listener(|v, _, _w, cx| {
                    v.lowdown_menu = None;
                    v.open_weather_sheet();
                    cx.notify();
                })))
                .child(row("gm-calendars", popup::Glyph::Calendar, "Calendars…", false).on_click(cx.listener(|v, _, _w, cx| {
                    v.lowdown_menu = None;
                    v.open_calendars(cx);
                    cx.notify();
                })))
                .child(row("gm-remove", popup::Glyph::Uninstall, "Remove glance", true).on_click(cx.listener(|v, _, _w, cx| {
                    v.lowdown_menu = None;
                    v.layout.home.lowdown = false;
                    v.lowdown = None;
                    tang_android_bridge::lowdown::watch(false);
                    v.save_layout(cx);
                    cx.notify();
                })))
                .into_any_element(),
        ]).collect()
    }

    fn wordmark_label(&self) -> String {
        // Trailing IME spaces stay visible only while typing.
        if self.editing_wordmark {
            return self.wordmark_field.text().to_string();
        }
        let raw = self.layout.wordmark_text.trim();
        if raw.is_empty() { "Tang".into() } else { raw.to_string() }
    }

    /// The wordmark's top layer while editing: the live field.
    fn wordmark_field_el(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.editing_wordmark {
            return None;
        }
        let t = self.themes.active();
        let (fill, _) = tang_ui::wall_text_pair(t.text(), t.bg());
        let style = tang_ui::text_field::TextFieldStyle::on(t, fill, popup::muted(t));
        Some(self.text_field_el("wm-field", FocusedField::Wordmark, &style, "Tang", cx))
    }

    fn geo_width(&self) -> f32 {
        self.geo.x0 * 2.0 + self.geo.cell_w * self.geo.cols as f32 - 2.0 * self.geo.left
    }

    fn package_label(&self, pkg: &str) -> String {
        self.apps.iter().find(|a| a.id.package() == pkg).map(|a| a.label.clone()).unwrap_or_else(|| pkg.to_string())
    }

    /// Widget picker group header: app label, PackageManager label, or a
    /// readable name — never the raw package id.
    fn provider_group_label(&self, p: &tang_android_bridge::widget_providers::Provider) -> String {
        let launch = self.apps.iter().find(|a| a.id.package() == p.package).map(|a| a.label.as_str());
        tang_android_bridge::widget_providers::group_label(launch, &p.app_label, &p.package)
    }

    /// Open the widget picker (optionally on one app's widgets) and load
    /// previews in the background.
    fn open_widget_picker(&mut self, pkg: Option<String>, cx: &mut Context<Self>) {
        let mut list = tang_android_bridge::widgets::providers();
        if let Some(p) = &pkg {
            list.retain(|w| &w.package == p);
        }
        list.sort_by_cached_key(|p| (self.provider_group_label(p).to_lowercase(), p.package.clone(), p.label.to_lowercase()));
        let todo: Vec<(String, u64)> = list.iter().filter(|p| !self.widget_previews.contains_key(&p.provider)).map(|p| (p.provider.clone(), p.serial)).collect();
        self.widget_picker = Some(list);
        self.widget_picker_pkg = pkg;
        self.widget_picker_scroll.set_offset(gpui::Point::default());
        if todo.is_empty() {
            return;
        }
        let scale = gpui_mobile::android::jni::platform().and_then(|p| p.primary_window()).map(|w| w.scale_factor()).unwrap_or(2.625);
        let (w, h) = ((96.0 * scale) as u32, (64.0 * scale) as u32);
        let task = cx.background_executor().spawn(async move {
            todo.into_iter().filter_map(|(p, serial)| tang_android_bridge::widgets::preview(&p, serial, w, h).map(|im| (p, im))).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let done = task.await;
            let _ = this.update(cx, |v, cx| {
                for (p, im) in done {
                    if let Some(img) = to_render_image(im) {
                        v.widget_previews.insert(p, img);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Widget picker: every installed provider, grouped by app.
    fn widget_picker_view(&self, top: f32, bottom: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let list = self.widget_picker.as_ref()?;
        use tang_core::a11y::{self as ax, flag as axf, Role as AxRole};
        let t = self.themes.active().clone();
        let cell_h = self.geo.cell_h.max(48.0);
        let mut body = div().id("widget-list").flex_1().min_h_0().flex().flex_col().overflow_y_scroll().track_scroll(&self.widget_picker_scroll);
        // Tang's own widgets first: drawn by Tang, placed like any widget.
        body = body.child(div().px_4().pt_4().pb_1().ty(Type::Label).text_color(c(t.accent())).relative().child("TANG").children(self.a11y.mark("wp-group/tang", AxRole::View, ax::widget_group("Tang"), axf::HEADING)));
        for (k, &(provider, label, cols, rows, _, _)) in lay::TANG_WIDGETS.iter().enumerate() {
            let Some(tsp) = lay::tang_spans(provider, self.geo.cols.max(1)) else { continue };
            if self.widget_picker_pkg.is_some() {
                break;
            }
            let preview: AnyElement = match provider {
                lay::TANG_WORDMARK => wordmark(&t, 64.0, &self.wordmark_label(), 120.0),
                lay::TANG_WORKSPACES => self.workspace_chips(96.0, cx),
                _ => div().w_full().px_2().ty(Type::Details).text_color(c(t.text())).text_center().truncate()
                    .child(tang_core::lowdown::preview_line(self.lowdown.as_ref())).into_any_element(),
            };
            body = body.child(
                div().id(("tang-widget", k)).relative().flex_none().min_h(px(80.0)).px_4().py_1().flex().items_center().gap_3()
                    .active(|d| d.bg(c(popup::muted(&t))))
                    // Long-press: drag it onto home (tap still adds).
                    .child(widget_drag::picker_lift(cx.entity().downgrade(), provider.to_string(), 0, true, tsp))
                    .child(div().relative().w(px(96.0)).h(px(64.0)).flex_none().rounded(px(12.0)).map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(12.0, tang_ui::skin::Kind::Well)) } else { d.bg(ca(t.bg(), 0x60)) }).overflow_hidden().flex().items_center().justify_center().child(preview))
                    .child(
                        div().flex_1().min_w_0().flex().flex_col()
                            .child(div().ty(Type::P).line_height(gpui::relative(popup::LINE)).text_color(c(t.text())).child(label))
                            // Placed full-width (cols = 0): show the grid's real width.
                            .child(div().ty(Type::Details).line_height(gpui::relative(popup::LINE)).text_color(c(t.text_dim())).child(format!("{}×{rows}", self.layout.columns.max(cols as u32)))),
                    )
                    .children(self.a11y.mark(format!("wp-tang/{k}"), AxRole::Button, ax::widget_provider(label, self.layout.columns.max(cols as u32), rows as u32), axf::CLICKABLE | axf::LONG_CLICKABLE))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        v.widget_picker = None;
                        v.add_tang_widget(provider);
                        cx.notify();
                    })),
            );
        }
        let mut last_pkg = String::new();
        for (n, p) in list.iter().enumerate() {
            if p.package != last_pkg {
                last_pkg = p.package.clone();
                let g = self.provider_group_label(p);
                body = body.child(div().px_4().pt_4().pb_1().ty(Type::Label).text_color(c(t.accent())).relative().child(g.to_uppercase()).children(self.a11y.mark(format!("wp-group/{n}"), AxRole::View, ax::widget_group(&g), axf::HEADING)));
            }
            let sp = self.provider_spans(p, cell_h);
            let (provider, serial) = (p.provider.clone(), p.serial);
            body = body.child(
                div().id(("widget-provider", n)).relative().flex_none().min_h(px(80.0)).px_4().py_1().flex().items_center().gap_3()
                    .active(|d| d.bg(c(popup::muted(&t))))
                    .child(widget_drag::picker_lift(cx.entity().downgrade(), provider.clone(), serial, false, sp))
                    .child(
                        div().relative().w(px(96.0)).h(px(64.0)).flex_none().rounded(px(12.0)).map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(12.0, tang_ui::skin::Kind::Well)) } else { d.bg(ca(t.bg(), 0x60)) }).overflow_hidden().flex().items_center().justify_center()
                            .children(self.widget_previews.get(&p.provider).map(|im| {
                                // C29 (P6): a preview arriving fades in over the muted slot.
                                let (a, mv) = self.toggles.appear(&(150, tkey(&p.provider)), Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
                                if mv { self.icons_moving.set(true) }
                                img(im.clone()).w(px(96.0)).h(px(64.0)).opacity(a.clamp(0.0, 1.0))
                            })),
                    )
                    .child(
                        // Long provider names wrap instead of clipping mid-word.
                        div().flex_1().min_w_0().flex().flex_col()
                            .child(div().ty(Type::P).line_height(gpui::relative(popup::LINE)).text_color(c(t.text())).child(p.label.clone()))
                            .child(div().ty(Type::Details).line_height(gpui::relative(popup::LINE)).text_color(c(t.text_dim())).child(format!("{}×{}", sp.def.0, sp.def.1))),
                    )
                    .children(self.a11y.mark(format!("wp-provider/{n}"), AxRole::Button, ax::widget_provider(&p.label, sp.def.0 as u32, sp.def.1 as u32), axf::CLICKABLE | axf::LONG_CLICKABLE))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        if v.pending_widget.is_some() || v.wdrag.is_some() {
                            return;
                        }
                        v.widget_picker = None;
                        match tang_android_bridge::widgets::add(&provider, serial) {
                            Some(id) => v.pending_widget = Some(widget_drag::PendingWidget::tap(id, provider.clone(), sp)),
                            None => actions::toast("Dang, that widget wouldn't."),
                        }
                        cx.notify();
                    })),
            );
        }
        if list.is_empty() && self.widget_picker_pkg.is_some() {
            body = body.child(div().px_4().py_3().ty(Type::P).text_color(c(t.text_dim())).child("Not a dang widget that dang would."));
        }
        body = body.child(div().h(px(24.0 + bottom)).flex_none());
        Some(
            div()
                .id("widget-picker")
                .absolute()
                .inset_0()
                .occlude()
                // TalkBack: home behind the picker is out of reach.
                .children(self.a11y.mark(format!("{}widget-picker", crate::a11y::COVER), tang_core::a11y::Role::Pane, tang_core::a11y::HM_WIDGETS, tang_core::a11y::flag::DISMISSABLE))
                .map(|d| if tang_ui::skin::on() { d.child(self.own_sheet()) } else { d.bg(c(t.surface())) })
                .pt(px(top))
                .flex()
                .flex_col()
                .child(
                    div().min_h(px(48.0)).px_2().flex().items_center().gap_2().flex_none().map(|d| if tang_ui::skin::on() { d.px_4().pt(px(8.0)).pb(px(8.0)).gap_4() } else { d })
                        .child(
                            div().id("widgets-back").relative().size(px(48.0)).flex().items_center().justify_center().children(tang_ui::skin::on().then(|| tang_ui::skin::piece(24.0, tang_ui::skin::Kind::Raised))).active(|d| d.opacity(0.7)).child(tang_ui::rec_glyph(tang_ui::RecGlyph::Back, c(t.text()), 24.0))
                                .children(self.a11y.mark("widgets-back", AxRole::Button, ax::WIDGET_PICKER_BACK, axf::CLICKABLE | axf::DISMISSABLE))
                                .on_click(cx.listener(|v, _, _w, cx| {
                                    v.widget_picker = None;
                                    cx.notify();
                                })),
                        )
                        .child(div().relative().ty(Type::H2).text_color(c(t.text())).child(tang_core::a11y::HM_WIDGETS).children(self.a11y.mark("widgets-title", AxRole::View, tang_core::a11y::HM_WIDGETS, axf::HEADING))),
                )
                .child(if tang_ui::skin::on() { feed_view::list_edges(body.into_any_element(), 0.0) } else { body.into_any_element() })
                .into_any_element(),
        )
    }

    /// Edit mode: does a touch at `p` start on the edited widget or one of
    /// its resize handles (28 dp reach, as `edit_pan` uses)?
    fn edit_touch_hits(&self, p: gpui::Point<gpui::Pixels>) -> bool {
        let Some(ed) = self.widget_edit.as_ref() else { return false };
        let Some(&(_, r)) = self.widget_rects.iter().find(|(id, _)| *id == ed.id) else { return false };
        let (x, y): (f32, f32) = (p.x.into(), p.y.into());
        x >= r[0] - 28.0 && x <= r[0] + r[2] + 28.0 && y >= r[1] - 28.0 && y <= r[1] + r[3] + 28.0
    }

    /// One pan step in widget edit mode.
    fn edit_pan(&mut self, e: &ScrollWheelEvent) -> bool {
        let g = self.geo;
        let Some(ed) = self.widget_edit.as_mut() else { return false };
        let ended = matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
        if ed.done == Some(e.position) {
            if ended {
                ed.done = None;
            }
            return true;
        }
        // A Move in progress: the widget is lifted and follows the pan
        // (across pages too, so its rect may be gone from this page).
        // Lifted by the long-press itself (Tang widget): LongPress moves drive it.
        if self.wdrag.as_ref().is_some_and(|d| d.pan.is_none()) {
            return false;
        }
        if let Some((start, ax, ay)) = self.wdrag.as_ref().and_then(|d| d.pan) {
            if start != e.position {
                return true;
            }
            let d = e.delta.pixel_delta(px(16.0));
            let (ax, ay) = (ax + f32::from(d.x), ay + f32::from(d.y));
            if let Some(w) = self.wdrag.as_mut() {
                w.pan = Some((start, ax, ay));
            }
            let p = gpui::point(start.x + px(ax), start.y + px(ay));
            self.widget_drag_move(p);
            if ended {
                // Lands on the next frame (the render tick's rest timer).
                self.edge_hold = None;
                if let Some(w) = self.wdrag.as_mut() {
                    w.last = Instant::now().checked_sub(WDRAG_PAN_REST * 2).unwrap_or(w.last);
                }
            }
            return true;
        }
        let Some(ed) = self.widget_edit.as_mut() else { return false };
        let Some(w) = self.layout.widgets.iter().find(|w| w.id == ed.id) else { return false };
        let Some(at) = w.at else { return false };
        let (sw, sh) = w.span(g.cols);
        let Some(&(_, r)) = self.widget_rects.iter().find(|(id, _)| *id == ed.id) else { return false };
        if ed.pan.is_none() {
            // An Ended / Cancelled step never starts an op: when the free 2-D
            // drag claims a touch, the axis-locked pan it replaces is cancelled
            // at the touch's start, and reading that as a fresh press (against
            // a widget rect that hasn't caught up with the last resize yet)
            // turned the second resize into a move.
            if ended {
                return false;
            }
            let (x, y): (f32, f32) = (e.position.x.into(), e.position.y.into());
            let near = |hx: f32, hy: f32| (x - hx).abs() < 28.0 && (y - hy).abs() < 28.0;
            let handles = w.limits(g.cols.max(1), g.rows.max(1)).handles;
            use tang_core::reorder::ResizeEdge as Edge;
            // Launcher3 AppWidgetResizeFrame: a handle on every resizable edge.
            let [hl, ht, hr, hb] = tang_core::reorder::handle_points([r[0], r[1], r[2], r[3]]);
            let op = if handles.0 && near(hr.0, hr.1) {
                EditOp::Edge(Edge::Right)
            } else if handles.0 && near(hl.0, hl.1) {
                EditOp::Edge(Edge::Left)
            } else if handles.1 && near(hb.0, hb.1) {
                EditOp::Edge(Edge::Bottom)
            } else if handles.1 && near(ht.0, ht.1) {
                EditOp::Edge(Edge::Top)
            } else if x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3] {
                // Move lifts the widget (widget_drag.rs): any page, icons slide aside.
                let id = ed.id;
                ed.cand = None;
                return self.lift_from_edit(id, e.position, r);
            } else {
                return false;
            };
            ed.pan = Some((op, e.position, 0.0, 0.0));
        }
        let id_of_edit = ed.id;
        let Some((op, start, ax, ay)) = ed.pan.as_mut() else { return false };
        if *start != e.position {
            ed.pan = None;
            return false;
        }
        let d = e.delta.pixel_delta(px(16.0));
        *ax += f32::from(d.x);
        *ay += f32::from(d.y);
        let (ax, ay, op) = (*ax, *ay, *op);
        // Launcher3 `AppWidgetResizeFrame`: the span steps only once the
        // handle is past RESIZE_THRESHOLD (0.66) of a cell beyond the steps
        // already taken (hysteresis both ways); the opposite edge stays put.
        let (cur_w, cur_h) = ed.cand.map_or((sw as i32, sh as i32), |c| (c.2 as i32, c.3 as i32));
        let cand0 = ed.cand.map_or((at.col as i32, at.row as i32, cur_w, cur_h), |c| (c.1 as i32, c.0, c.2 as i32, c.3 as i32));
        let lim = w.limits(g.cols.max(1), g.rows.max(1));
        // A widget already past its limits may only move back toward them.
        let max = ((lim.max.0 as i32).max(sw as i32), (lim.max.1 as i32).max(sh as i32));
        let min = (lim.min.0 as i32, lim.min.1 as i32);
        let EditOp::Edge(edge) = op;
        let (col, row, cw, ch) = tang_core::reorder::resize_step(edge, (at.col as i32, at.row as i32, sw as i32, sh as i32), cand0,
            (ax / g.cell_w, ay / g.cell_h), min, max, (g.cols as i32, g.rows as i32));
        let cur_col = cand0.0;
        let changed = (cw, ch, col) != (cur_w, cur_h, cur_col);
        let dir = edge.dir();
        // Launcher3 `createAreaForResize`: a step that can't push its
        // neighbours aside (in the handle's direction) doesn't happen.
        let ok = !changed || self.edit_solve(id_of_edit, row, col as u32, cw as u32, ch as u32, dir).is_some();
        let Some(ed) = self.widget_edit.as_mut() else { return false };
        if ok {
            ed.cand = Some((row, col as u32, cw as u32, ch as u32));
        } else if ed.cand.is_none() {
            ed.cand = Some((cand0.1, cand0.0 as u32, cur_w as u32, cur_h as u32));
        }
        ed.last = Instant::now();
        if ended {
            ed.done = Some(e.position);
            ed.pan = None;
            self.commit_edit();
        }
        true
    }

    /// The page with widget `id` at data (row, col) sized w×h, its
    /// neighbours (icons and widgets) pushed aside by the reorder solver in
    /// `dir` (Launcher3 `createAreaForResize`): (cells, page widgets, other
    /// widgets), rows renumbered when `row` < 0. `None` = no room.
    fn edit_solve(&self, id: i32, row: i32, col: u32, w: u32, h: u32, dir: (i32, i32)) -> Option<(Vec<Cell>, Vec<lay::HostedWidget>, Vec<lay::HostedWidget>)> {
        use tang_core::reorder::{self, Piece, Span};
        let cols = self.geo.cols.max(1);
        let ws = self.current_ws();
        // Rows above the first used row: renumber everything down first.
        let dr = if row < 0 { (-row) as u32 } else { 0 };
        let mut cells = self.layout.cells(ws).clone();
        let here: std::collections::HashSet<i32> = self.layout.page_widgets(ws).iter().map(|w| w.id).collect();
        let (mut widgets, others): (Vec<_>, Vec<_>) = self.layout.widgets.iter().cloned().partition(|w| here.contains(&w.id));
        for c in cells.iter_mut() {
            c.row += dr;
        }
        for x in widgets.iter_mut() {
            if let Some(p) = &mut x.at {
                p.row += dr;
            }
        }
        let bound = self.geo.rows + dr;
        let at = lay::Pos { row: (row + dr as i32) as u32, col };
        let mut pieces: Vec<Piece> = cells.iter().map(|c| Piece { at: Span::new(c.col as i32, c.row as i32, 1, 1), movable: true }).collect();
        let movers: Vec<usize> = (0..widgets.len()).filter(|&i| widgets[i].id != id && widgets[i].at.is_some()).collect();
        for &i in &movers {
            let (p, (sw, sh)) = (widgets[i].at.unwrap(), widgets[i].span(cols));
            pieces.push(Piece { at: Span::new(p.col as i32, p.row as i32, sw as i32, sh as i32), movable: true });
        }
        let pos = reorder::area_for_resize(&pieces, cols as i32, bound as i32, Span::new(at.col as i32, at.row as i32, w as i32, h as i32), dir)?;
        for (c, p) in cells.iter_mut().zip(&pos) {
            c.row = p.y as u32;
            c.col = p.x as u32;
        }
        for (k, &i) in movers.iter().enumerate() {
            let p = pos[cells.len() + k];
            widgets[i].at = Some(lay::Pos { row: p.y as u32, col: p.x as u32 });
        }
        if let Some(x) = widgets.iter_mut().find(|x| x.id == id) {
            x.at = Some(at);
            x.cols = w as u8;
            x.rows = h as u8;
        }
        Some((cells, widgets, others))
    }

    /// Apply the edit candidate: neighbours pushed aside by the solver
    /// (else it snaps back).
    fn commit_edit(&mut self) {
        let Some(ed) = self.widget_edit.as_mut() else { return };
        let Some((row, col, w, h)) = ed.cand.take() else { return };
        let id = ed.id;
        let cols = self.geo.cols.max(1);
        let cur = self.layout.widgets.iter().find(|x| x.id == id).map(|x| x.span(cols));
        let dir = if cur.is_some_and(|c| c.0 != w) { (1, 0) } else { (0, 1) };
        let Some((cells, widgets, others)) = self.edit_solve(id, row, col, w, h, dir) else {
            self.buzz(actions::Haptic::Reject);
            return;
        };
        let ws = self.current_ws();
        *self.layout.cells_mut(ws) = cells;
        self.layout.widgets = widgets.into_iter().chain(others).collect();
        self.layout_dirty = true;
        self.buzz(actions::Haptic::Confirm);
    }

    /// Edit-mode chrome over the widget: outline at the candidate, handles,
    /// Remove / Done. The widget's own View hides while editing.
    fn widget_edit_view(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(ed) = self.widget_edit.as_ref() else { return vec![] };
        let t = self.themes.active();
        let g = self.geo;
        let entity = cx.entity().downgrade();
        let last_touch = self.edit_touch_last.clone();
        let pan_canvas = {
            // Pans anywhere: the edit decides by where they start.
                canvas(|_, _, _| {}, move |_, _, window, _| {
                    // A touch that starts on the widget or a handle is claimed as
                    // a free 2-D drag: GPUI's pans lock to their first axis, which
                    // made moving / resizing diagonally impossible.
                    {
                        let entity = entity.clone();
                        // Survives re-renders: this listener is re-registered every paint.
                        let last = last_touch.clone();
                        window.on_mouse_event(move |e: &gpui::TouchDragEvent, phase, window, cx| {
                            if !phase.bubble() {
                                return;
                            }
                            let Some(entity) = entity.upgrade() else { return };
                            if e.phase == TouchPhase::Started {
                                let on = entity.read(cx).edit_touch_hits(e.start_position);
                                if on {
                                    last.set(Some(e.start_position));
                                    window.prevent_default();
                                }
                                return;
                            }
                            let Some(prev) = last.get() else { return };
                            let ended = matches!(e.phase, TouchPhase::Ended | TouchPhase::Cancelled);
                            last.set(if ended { None } else { Some(e.position) });
                            let step = ScrollWheelEvent {
                                position: e.start_position,
                                delta: gpui::ScrollDelta::Pixels(e.position - prev),
                                modifiers: Default::default(),
                                touch_phase: if ended { e.phase } else { TouchPhase::Moved },
                            };
                            entity.update(cx, |v, cx| {
                                if v.edit_pan(&step) {
                                    cx.notify();
                                }
                            });
                            cx.stop_propagation();
                        });
                    }
                    let entity = entity.clone();
                    window.on_mouse_event(move |e: &ScrollWheelEvent, phase, _w, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let Some(entity) = entity.upgrade() else { return };
                        let used = entity.update(cx, |v, cx| {
                            let r = v.edit_pan(e);
                            if r {
                                cx.notify();
                            }
                            r
                        });
                        if used {
                            cx.stop_propagation();
                        }
                    });
                })
                .absolute()
                .inset_0()
                .into_any_element()
        };
        // Lifted (moving, maybe to another page): the ghost stands in for the
        // chrome; only the pan listener stays.
        if self.wdrag.as_ref().is_some_and(|d| d.lifted) {
            return vec![pan_canvas];
        }
        let Some(&(_, r)) = self.widget_rects.iter().find(|(id, _)| *id == ed.id) else { return vec![pan_canvas] };
        let full_top = g.dock_top - g.rows as f32 * g.cell_h;
        let rect = match ed.cand {
            Some((row, col, w, h)) => [g.x0 + col as f32 * g.cell_w, full_top + row as f32 * g.cell_h, w as f32 * g.cell_w, h as f32 * g.cell_h],
            None => r,
        };
        // B10 (P8 ring move): the candidate rect springs between cells (LIFT).
        let rect = self.spring_rect(&self.we_anim, rect);
        self.we_last.set((ed.id, rect));
        let tang = self.layout.widgets.iter().find(|w| w.id == ed.id).and_then(|w| lay::TANG_WIDGETS.iter().find(|x| x.0 == w.provider)).copied();
        let label = match tang {
            Some(x) => x.1.to_string(),
            None => self.layout.widgets.iter().find(|w| w.id == ed.id).map(|w| self.package_label(w.provider.split('/').next().unwrap_or(""))).unwrap_or_default(),
        };
        let preview = self.layout.widgets.iter().find(|w| w.id == ed.id).and_then(|w| self.widget_previews.get(&w.provider).cloned());
        let handles = self.layout.widgets.iter().find(|w| w.id == ed.id).map_or((true, true), |w| w.limits(g.cols.max(1), g.rows.max(1)).handles);
        // Handles sit on the frame border (Launcher3; 24 dp, 48 dp hit area
        // via edit_pan's 28 dp radius); widget rects keep ≥16 dp from the
        // screen edge, so a dot is never clipped.
        let handle = |x: f32, y: f32| div().absolute().left(px(x - 12.0)).top(px(y - 12.0)).size(px(24.0)).rounded(px(12.0)).bg(c(t.accent())).when(!tang_ui::skin::on(), |d| d.border_2().border_color(c(t.text())));
        let hp = tang_core::reorder::handle_points([rect[0], rect[1], rect[2], rect[3]]);
        // The bar clears the top/bottom handle dot (12 dp radius on the border).
        let bar_y = if rect[1] > 76.0 { rect[1] - 60.0 } else { rect[1] + rect[3] + 20.0 };
        let id = ed.id;
        // A tap anywhere off the widget (and its handles) locks the edit in
        // and leaves edit mode, like Done (user, 2026-11-30). A press that
        // starts on the widget or a handle is a drag, never a tap-off.
        let tap_off = div().id("wedit-tap-off").absolute().inset_0()
            .on_mouse_down(MouseButton::Left, cx.listener(|v, e: &MouseDownEvent, _w, _cx| {
                v.edit_tap_from = (!v.edit_touch_hits(e.position)).then_some(e.position);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, e: &gpui::MouseUpEvent, _w, cx| {
                let Some(p0) = v.edit_tap_from.take() else { return };
                let d = e.position - p0;
                if f32::from(d.x).abs() < 16.0 && f32::from(d.y).abs() < 16.0 {
                    v.commit_edit();
                    v.widget_edit = None;
                    cx.notify();
                }
            }))
            .into_any_element();
        vec![
            tap_off,
            pan_canvas,
            div()
                .absolute()
                .left(px(rect[0] + 2.0))
                .top(px(rect[1] + 2.0))
                .w(px(rect[2] - 4.0))
                .h(px(rect[3] - 4.0))
                .rounded(px(16.0))
                .border_2()
                .border_color(c(t.accent()))
                // Tang widgets draw live under the frame (Pixel: the selected
                // widget stays as is, only the ring and handles are added).
                .when(tang.is_none(), |d| d.bg(ca(t.surface(), 0xb0)))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .ty(Type::P)
                .text_color(c(t.text()))
                .child(match (tang, preview) {
                    (Some(_), _) => div().into_any_element(),
                    (None, Some(im)) => img(im).w(px((rect[2] - 16.0).max(16.0))).h(px((rect[3] - 16.0).max(16.0))).into_any_element(),
                    (None, None) => div().font_family("Righteous").text_size(tang_ui::rem(16.0)).text_color(c(t.text())).child(label).into_any_element(),
                })
                .into_any_element(),
            // Handles per axis only where the widget can resize (Launcher3
            // `AppWidgetResizeFrame`: resizeMode, min < grid, max > 1, min < max).
            // motion: static (fixed per widget while edit is open; the edit chrome animates as a whole)
            if handles.0 { handle(hp[2].0, hp[2].1).into_any_element() } else { div().into_any_element() },
            if handles.0 { handle(hp[0].0, hp[0].1).into_any_element() } else { div().into_any_element() },
            if handles.1 { handle(hp[3].0, hp[3].1).into_any_element() } else { div().into_any_element() },
            if handles.1 { handle(hp[1].0, hp[1].1).into_any_element() } else { div().into_any_element() },
            // The bar starts at the widget's left edge but stays on screen:
            // the leading spacer shrinks first (a widget right of centre
            // otherwise pushed "Done" off the edge).
            // The bar's keys are glass: drawn from here, under their glyphs.
            self.float_marker().unwrap_or_else(|| div().into_any_element()),
            div()
                .absolute()
                .left(px(WEDIT_BAR_MARGIN))
                .right(px(WEDIT_BAR_MARGIN))
                .top(px(bar_y))
                .flex()
                .gap_2()
                .child(div().flex_shrink(1.0).min_w_0().w(px((rect[0] - 2.0 * WEDIT_BAR_MARGIN).max(0.0))))
                .child(
                    // Common actions are icon buttons with literal labels:
                    // Remove = ✕ (as the drag Remove target; undo snackbar after).
                    self.icon_btn("wedit-remove", "", "Remove", tang_ui::glyph::Glyph::Close, if tang_ui::skin::on() { t.text() } else { t.bg() }, 40.0).map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::float(20.0)) } else { d.bg(c(t.text())) })
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            v.widget_edit = None;
                            v.remove_widget_with_undo(id, cx);
                            cx.notify();
                        })),
                )
                // Tang-only settings (wordmark text, lowdown) live behind ⋮.
                // motion: static (fixed per widget while edit is open; the edit chrome animates as a whole)
                .when(tang.is_some_and(|x| x.0 == lay::TANG_WORDMARK || x.0 == lay::TANG_LOWDOWN), |d| d.child(
                    div().id("wedit-more").relative().flex_none().px_3().py_2().rounded(px(16.0)).map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::float(16.0)) } else { d.bg(c(t.text())) }).flex().flex_col().gap(px(2.0)).items_center().justify_center()
                        .children(self.a11y.mark("wedit-more", tang_core::a11y::Role::Button, "More options", tang_core::a11y::flag::CLICKABLE))
                        .children((0..3).map(|_| div().size(px(4.0)).rounded_full().bg(c(if tang_ui::skin::on() { t.text() } else { t.bg() }))))
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            v.widget_edit = None;
                            v.widget_menu = Some(gpui::point(px(rect[0] + rect[2] / 2.0), px(rect[1] + rect[3] / 2.0)));
                            v.widget_target = Some(id);
                            cx.notify();
                        })),
                ))
                .child(
                    self.icon_btn("wedit-done", "", "Done", tang_ui::glyph::Glyph::Check, if tang_ui::skin::on() { t.accent() } else { t.bg() }, 40.0).map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::float(20.0)) } else { d.bg(c(t.accent())) })
                        .on_click(cx.listener(|v, _, _w, cx| {
                            v.widget_edit = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        ]
    }

    /// Launcher3 `initSpans` for an Android provider on the current grid:
    /// its default and minimum spans from the provider's dp sizes.
    fn provider_spans(&self, p: &tang_android_bridge::widgets::Provider, cell_h: f32) -> lay::Spans {
        let size = lay::ProviderSize {
            min_w: p.min_w_dp,
            min_h: p.min_h_dp,
            min_resize_w: p.min_resize_w_dp,
            min_resize_h: p.min_resize_h_dp,
            max_resize_w: p.max_resize_w_dp,
            max_resize_h: p.max_resize_h_dp,
            target_cols: p.target_cols,
            target_rows: p.target_rows,
            resize_mode: p.resize_mode,
        };
        lay::spans(&size, self.geo.cols.max(1), self.geo.rows.max(1), self.geo.cell_w, cell_h)
    }

    /// Put a newly added widget at its default size in the first free
    /// area (Launcher3 `findSpaceOnWorkspace`): the page shown, else any
    /// grid page from the first, else a new page after the last. Never the
    /// legacy stack: with no room at all it is refused with a toast (false).
    pub(super) fn place_new_widget(&mut self, id: i32, provider: String, sp: lay::Spans) -> bool {
        let (cols, grid_rows) = (self.geo.cols.max(1), self.geo.rows.max(1));
        // Unknown width: 2 cells (Launcher3's 2x2 fallback), never the whole row.
        let span = if sp.def.0 == 0 { cols.min(2) as u8 } else { sp.def.0.min(cols) as u8 };
        let rows = sp.def.1.clamp(1, grid_rows) as u8;
        let (min_cols, min_rows, max_cols, max_rows) = if provider.starts_with("tang:") { (0, 1, 0, 0) } else { widget_drag::limit_fields(&sp) };
        // New widgets land in the workspace shown, from the page shown.
        let ws = self.current_ws();
        let from = self.layout.grid_index(ws).unwrap_or(0);
        let Some((pi, at, _made)) = self.layout.find_widget_home(ws, from, span as u32, rows as u32, cols, grid_rows) else {
            self.buzz(actions::Haptic::Reject);
            actions::toast("No room for that thang, the whole gang's packed. Dang!");
            return false;
        };
        let page = self.layout.workspaces[ws].pages[pi].id.clone();
        let tag = self.layout.widget_ws_tag(ws);
        self.layout.widgets.push(lay::HostedWidget { id, provider, rows, min_rows, at: Some(at), cols: span, page: page.clone(), ws: tag, min_cols, max_cols, max_rows });
        if pi != from {
            // Landed further along: show it there (PAGE slide).
            self.go_page_animated(&page);
        }
        self.layout_dirty = true;
        true
    }

    /// Record a soak event for today and save soak.toml in the background.
    fn soak_note(&mut self, what: &str, f: impl FnOnce(&mut tang_core::soak::Soak, &str), cx: &mut Context<Self>) {
        let today = actions::today();
        if today.is_empty() {
            return;
        }
        f(&mut self.soak, &today);
        log::info!("tang soak: {what} {today}");
        let soak = self.soak.clone();
        let path = self.paths.soak.clone();
        let (w, gen) = (self.soak_writer.clone(), self.soak_writer.ticket());
        cx.background_executor().spawn(async move { w.write(gen, "soak.toml", || tang_core::config::save(&path, &soak)) }).detach();
    }

    /// Notification summary for an app (same profile and package).
    fn notif_for(&self, id: &AppId) -> Option<&tang_android_bridge::events::AppNotifs> {
        let &i = self.by_id.get(id)?;
        let r = &self.raw[i];
        self.notifs.get(&(r.serial, r.pkg.clone()))
    }

    /// Accept or decline the parked pin request.
    fn answer_pin(&mut self, add: bool, cx: &mut Context<Self>) {
        let Some(r) = self.pin_request.take() else { return };
        if !add {
            actions::pin_decline();
            return;
        }
        let (cols, rows) = (self.geo.cols.max(1), self.geo.rows.max(1));
        if r.kind == 0 {
            // Shortcut: the owning app's id (same package and profile) carries it.
            let my = actions::my_serial();
            let app = self.raw.iter().find(|a| a.pkg == r.package && (a.serial == r.serial || r.serial == 0 && a.serial == my)).map(|a| a.id());
            let Some(app) = app else {
                actions::pin_decline();
                return actions::toast("Tang says who did?");
            };
            if !actions::pin_accept_shortcut() {
                return actions::toast("The app snatched its shortcut back. Rude.");
            }
            let item = Item::Shortcut(lay::PinnedShortcut { app, id: r.key.clone(), label: r.label.clone() });
            let ws = self.current_ws();
            match lay::first_free(&lay::with_widget_blocks(self.layout.cells(ws), &self.layout.page_widgets(ws), cols, None), cols, rows) {
                Some(p) => {
                    self.layout.cells_mut(ws).push(lay::Cell { row: p.row, col: p.col, item });
                    self.buzz(actions::Haptic::Confirm);
                    self.save_layout(cx);
                }
                None => actions::toast("Home's packed... Dang!"),
            }
        } else {
            let Some(id) = tang_android_bridge::widgets::allocate() else { return };
            if actions::pin_accept_widget(id) {
                // The provider's own cell spans (as the picker uses), so a
                // pinned 2x1 lands 2x1 and icons can share its rows.
                let cell_h = self.geo.cell_h.max(48.0);
                let sp = tang_android_bridge::widgets::providers()
                    .iter()
                    .find(|p| p.provider == r.key)
                    .map(|p| self.provider_spans(p, cell_h))
                    .unwrap_or(lay::Spans { min: (1, 1), def: (2, 2), max: (0, 0), handles: (true, true) });
                if self.place_new_widget(id, r.key.clone(), sp) {
                    self.buzz(actions::Haptic::Confirm);
                    self.save_layout(cx);
                } else {
                    tang_android_bridge::widgets::remove(id);
                }
            } else {
                tang_android_bridge::widgets::free(id);
                actions::toast("The app snatched its widget back. Rude as hell.");
            }
        }
    }

    /// Confirm sheet for an app's "Add to Home screen" request.
    fn pin_sheet_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = self.pin_request.as_ref()?;
        let t = self.themes.active();
        let what = if r.kind == 0 { "shortcut" } else { "widget" };
        let app_label = self.package_label(&r.package);
        let icon = self
            .raw
            .iter()
            .position(|a| a.pkg == r.package)
            .and_then(|i| self.icons.get(&self.raw[i].id()))
            .map(|(_, im)| img(im.clone()).size(px(48.0)).into_any_element());
        Some(
            div()
                .id("pin-sheet")
                .children(self.a11y.mark(format!("{}pin-sheet", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_SHEET, tang_core::a11y::flag::DISMISSABLE))
                .absolute()
                .inset_0()
                .occlude()
                .bg(tang_ui::scrim(tang_theme::Rgb(0), 0x80))
                .flex()
                .flex_col()
                .justify_end()
                .child(
                    tang_ui::card(t)
                        .m_3()
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div().flex().items_center().gap_3()
                                .children(icon)
                                .child(div().flex().flex_col()
                                    .child(div().ty(Type::H3).text_color(c(t.text())).child(format!("Put “{}”'s thang on Home?", r.label)))
                                    .child(div().ty(Type::P).text_color(c(t.text_dim())).child(format!("{app_label} · {what}")))),
                        )
                        .child(
                            tang_ui::button_pair()
                                .child(self.btn(tang_ui::button("pin-cancel", "Cancel").outlined().split(), false).on_click(cx.listener(|v, _, _w, cx| {
                                    v.answer_pin(false, cx);
                                    cx.notify();
                                })))
                                .child(self.btn(tang_ui::button("pin-add", "Add").split(), false).on_click(cx.listener(|v, _, _w, cx| {
                                    v.answer_pin(true, cx);
                                    cx.notify();
                                }))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Whether any sheet, scrim or menu that covers home is open, so native
    /// widget views (which sit above the GPUI surface) must be hidden.
    fn overlays_cover_home(&self) -> bool {
        // Every sheet / scrim GPUI draws over home: native widget views sit
        // above the GPUI surface, so anything that covers home must hide
        // them (they fade, WidgetHost.setVisible) or they float on top.
        self.drawer_open()
            || self.menu.is_some()
            || self.home_menu.is_some()
            || self.widget_menu.is_some()
            || self.widget_picker.is_some()
            || self.settings_open
            || self.shape_picker
            || self.pin_request.is_some()
            || self.widget_edit.is_some()
            || self.folder_open.is_some()
            || self.folder_menu.is_some()
            || self.folder_confirm_remove.is_some()
            || self.preview.is_some()
            || self.edit.screen.is_some()
            || self.edit.add_page
            || self.edit.picker.is_some()
            || self.edit.confirm.is_some()
            || self.weather_sheet.is_some()
            || self.weather_details
            || self.day_sheet
            || self.calendars.is_some()
            || self.icon_picker.is_some()
            || self.lowdown_menu.is_some()
            || self.drag.as_ref().is_some_and(|d| d.lifted)
            || self.wdrag.as_ref().is_some_and(|d| d.lifted)
    }

    /// Push widget placement / visibility to WidgetHost when it changed.
    fn sync_widgets(&mut self, scale: f32, home_visible: bool, vw: f32) {
        let shown = home_visible && !self.overlays_cover_home();
        // A dropped widget still binding / configuring has no view yet.
        let pending = self.pending_widget.as_ref().map(|p| p.id);
        // Once per run, with the layout loaded and no widget mid-add / drag:
        // free host ids layout.toml no longer lists (restored backup, removal
        // saved while the app was dead), or they stay bound forever.
        // Not during an Undo window either: the removed widget's id is out of
        // `layout.widgets` but Undo would bring it back (freed = dead frame).
        if !self.widgets_reconciled && pending.is_none() && self.wdrag.is_none() && self.pending_removal.is_none() {
            if let Some(bound) = tang_android_bridge::widgets::bound_ids() {
                self.widgets_reconciled = true;
                for id in self.layout.leaked_widget_ids(&bound, pending) {
                    log::info!("freeing leaked widget id {id} (not in layout)");
                    tang_android_bridge::widgets::remove(id);
                }
            }
        }
        // The neighbouring grid pages' app widgets get frames too, one page
        // away: WidgetHost's translation slides them in with their page.
        let neighbours = if self.wdrag.is_none() && self.drag.is_none() { self.neighbour_widget_rects(vw, false) } else { vec![] };
        let rects: Vec<(i32, [i32; 4])> = self
            .widget_rects
            .iter()
            .copied()
            .chain(neighbours.into_iter().map(|(id, _, r)| (id, r)))
            .filter(|(id, _)| *id >= 0 && Some(*id) != pending)
            .map(|(id, r)| (id, tang_core::widget_geom::to_px(r, scale)))
            .collect();
        if rects != self.widget_sent {
            let ids: Vec<i32> = rects.iter().map(|(id, _)| *id).collect();
            tang_android_bridge::widgets::retain(&ids);
            for (id, r) in &rects {
                let dp = ((r[2] as f32 / scale) as i32, (r[3] as f32 / scale) as i32);
                tang_android_bridge::widgets::place(*id, *r, dp);
            }
            self.widget_sent = rects;
        }
        if self.widgets_shown != Some(shown) {
            self.widgets_shown = Some(shown);
            tang_android_bridge::widgets::set_visible(shown);
        }
    }

    /// C23 (§5.3): native widget frames ride the page offset and the far
    /// jump, and fade with home (search swap) and the chrome α; sent only on
    /// change (quantised to 0.5 px / 1 %), never per frame at rest.
    fn widgets_motion(&mut self, scale: f32, dx_dp: f32, alpha: f32) {
        let q = tang_core::widget_geom::motion_q(dx_dp, scale, alpha);
        if self.widget_motion_sent != Some(q) {
            self.widget_motion_sent = Some(q);
            tang_android_bridge::widgets::transform(q.0, q.1);
        }
    }

    /// Widget menu: Edit text · size 1·2·3 rows · Remove.
    fn widget_menu_view(&self, vw: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(at) = self.widget_menu else { return vec![] };
        let t = self.themes.active();
        let w = 256.0;
        let x = (f32::from(at.x) - w / 2.0).clamp(12.0, vw - w - 12.0);
        // Under the widget's slot when we know it (Tang widgets), with a notch
        // pointing up at it; else under the press point.
        let slot = self.widget_target.and_then(|id| self.widget_rects.iter().find(|(w, _)| *w == id)).map(|(_, r)| *r);
        let y = slot.map_or(f32::from(at.y) + 24.0, |r| r[1] + r[3] + 12.0);
        let notch_x = slot.map_or(f32::from(at.x), |r| r[0] + r[2] / 2.0).clamp(x + 24.0, x + w - 24.0);
        let target = self.widget_target;
        let prov = target.and_then(|id| self.layout.widgets.iter().find(|w| w.id == id)).map(|w| w.provider.clone()).unwrap_or_default();
        let tang = lay::TANG_WIDGETS.iter().find(|x| x.0 == prov).copied();
        let is_wordmark = target.is_none() || prov == lay::TANG_WORDMARK;
        let is_lowdown = prov == lay::TANG_LOWDOWN;
        let placed = target.is_some_and(|id| self.layout.widgets.iter().any(|w| w.id == id && w.at.is_some()));
        let (cur, range, title) = match target {
            None => (self.layout.home.wordmark_rows, *lay::WORDMARK_ROWS.start()..=*lay::WORDMARK_ROWS.end(), "TANG BANG".to_string()),
            Some(id) => {
                let w = self.layout.widgets.iter().find(|w| w.id == id);
                (
                    w.map_or(1, |w| w.rows),
                    // Never smaller than the provider's minimum height.
                    w.map_or(1, |w| w.min_rows.clamp(*lay::WIDGET_ROWS.start(), *lay::WIDGET_ROWS.end()))..=tang.map_or(*lay::WIDGET_ROWS.end(), |x| x.5),
                tang.map_or("WIDGET".to_string(), |x| x.1.to_uppercase()),
                )
            }
        };
        vec![
            div()
                .id("widget-menu-scrim")
                .children(self.a11y.mark(format!("{}widget-menu", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_MENU, tang_core::a11y::flag::DISMISSABLE))
                .absolute()
                .inset_0()
                .occlude()
                // Home dims behind the menu (bg at ~55 %, Phase 6 design); the
                // long-pressed widget is redrawn above it.
                .bg(tang_ui::scrim(t.bg(), 0x8c))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.widget_menu = None;
                    cx.notify();
                }))
                .into_any_element(),
            // The long-pressed Tang widget stays bright above the scrim.
            match target.filter(|&id| id < 0).and_then(|id| self.tang_widget_view(id, cx)) {
                Some(el) => el,
                None => div().into_any_element(),
            },
            div().absolute().left(px(notch_x - 8.0)).top(px(y - 8.0)).w(px(16.0)).h(px(9.0)).child(popup::notch(c(t.surface()), c(t.text()), false)).into_any_element(),
            tang_ui::card(t)
                .id("widget-menu")
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .py_1()
                .occlude()
                // What the popup is, for TalkBack (the rows mark themselves).
                .children(self.a11y.mark("widget-menu-pane", tang_core::a11y::Role::Pane, format!("{title}, widget menu"), 0))
                .flex()
                .flex_col()
                .child(div().px_4().pt_2().ty(Type::Details).text_color(c(t.text_dim())).child(title))
                // Placed widgets resize with their edit handles (the picker
                // could overlap neighbours); it stays for the stack fallback.
                // motion: static (menu rows fixed while the menu is open; the menu animates as a whole)
                .when(!placed, |d| d.child(
                    div().h(px(48.0)).px_4().flex().items_center().gap_3()
                        .child(div().flex_1().min_w_0().text_color(c(t.text())).child("Size (rows)"))
                        .child(div().flex().map(|d| if tang_ui::skin::on() { d.relative().rounded(px(24.0)).child(tang_ui::skin::piece(24.0, tang_ui::skin::Kind::Well)) } else { d.rounded(px(12.0)).border_2().border_color(c(t.text())).overflow_hidden() }).children(
                            range.map(|n| {
                                let on = cur == n;
                                // Full 48 dp tiles like the dock-rows segments (the audit
                                // minimum): the inset-0 node IS the hit area, no slop.
                                div().id(("wm-rows", n as usize)).relative().flex_none().w(px(48.0)).h(px(48.0)).flex().items_center().justify_center()
                                    .children(self.a11y.mark(format!("widget-rows/{n}"), tang_core::a11y::Role::Button, format!("Size {n} rows"), tang_core::a11y::flag::CLICKABLE | if on { tang_core::a11y::flag::SELECTED } else { 0 }))
                                    .when(on, |d| if tang_ui::skin::on() { d.child(div().absolute().inset(px(4.0)).child(tang_ui::skin::piece(20.0, tang_ui::skin::Kind::Pill))) } else { d.bg(c(t.accent())) })
                                    .text_color(c(match (on, tang_ui::skin::on()) { (true, true) => t.accent(), (true, false) => t.bg(), _ => t.text() }))
                                    .child(n.to_string())
                                    .on_click(cx.listener(move |v, _, _w, cx| {
                                        match target {
                                            None => v.layout.home.wordmark_rows = n,
                                            Some(id) => {
                                                if let Some(w) = v.layout.widgets.iter_mut().find(|w| w.id == id) {
                                                    w.rows = n;
                                                }
                                            }
                                        }
                                        v.save_layout(cx);
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            }).collect::<Vec<_>>(),
                        )),
                ))
                // motion: static (menu rows fixed while the menu is open; the menu animates as a whole)
                .when(is_lowdown, |d| d
                    .when(self.lowdown_top.is_some(), |d| d.child(popup::row(t, "gl-mute", popup::Row::new(popup::Glyph::Close, "Not this thang"))
                        .on_click(cx.listener(|v, _, _w, cx| {
                            v.widget_menu = None;
                            v.mute_lowdown_top();
                            cx.notify();
                        }))
                        .relative()
                        .children(self.a11y.mark("gl-mute", tang_core::a11y::Role::Button, "Not this thang", tang_core::a11y::flag::CLICKABLE))))
                    .child(popup::row(t, "gl-settings", popup::Row::new(popup::Glyph::Calendar, "Settings"))
                        .on_click(cx.listener(|v, _, _w, cx| {
                            v.widget_menu = None;
                            v.open_settings(Some(tang_core::tang_settings::Section::Lowdown));
                            cx.notify();
                        }))
                        .relative()
                        .children(self.a11y.mark("gl-settings", tang_core::a11y::Role::Button, "Settings", tang_core::a11y::flag::CLICKABLE)))
                    .child(popup::row(t, "gl-weather", popup::Row::new(popup::Glyph::Cloud, "Weather…"))
                        .on_click(cx.listener(|v, _, _w, cx| {
                            v.widget_menu = None;
                            v.open_weather_sheet();
                            cx.notify();
                        }))
                        .relative()
                        .children(self.a11y.mark("gl-weather", tang_core::a11y::Role::Button, "Weather…", tang_core::a11y::flag::CLICKABLE)))
                    .child(popup::row(t, "gl-calendars", popup::Row::new(popup::Glyph::Calendar, "Calendars…"))
                        .on_click(cx.listener(|v, _, _w, cx| {
                            v.widget_menu = None;
                            v.open_calendars(cx);
                            cx.notify();
                        }))
                        .relative()
                        .children(self.a11y.mark("gl-calendars", tang_core::a11y::Role::Button, "Calendars…", tang_core::a11y::flag::CLICKABLE))))
                // motion: static (menu rows fixed while the menu is open; the menu animates as a whole)
                .when(is_wordmark, |d| d.child(
                    popup::row(t, "wm-edit", popup::Row::new(popup::Glyph::Keyboard, "Edit text"))
                        .on_click(cx.listener(|v, _, _w, cx| {
                            v.widget_menu = None;
                            if v.layout.wordmark_text.is_empty() {
                                v.layout.wordmark_text = "Tang".into();
                            }
                            v.wordmark_field = text_input::single(&v.layout.wordmark_text, text_input::cap::WORDMARK);
                            v.editing_wordmark = true;
                            v.focus_field(FocusedField::Wordmark);
                            cx.notify();
                        }))
                        .relative()
                        .children(self.a11y.mark("wm-edit", tang_core::a11y::Role::Button, "Edit text", tang_core::a11y::flag::CLICKABLE)),
                ))
                // Deep link into the unified settings screen (Phase 8).
                // motion: static (menu rows fixed while the menu is open; the menu animates as a whole)
                .when(is_wordmark || prov == lay::TANG_WORKSPACES, |d| {
                    let sec = if is_wordmark { TSection::Look } else { TSection::Workspaces };
                    d.child(popup::row(t, "wm-settings", popup::Row::new(popup::Glyph::Bolt, "Settings"))
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            v.widget_menu = None;
                            v.open_settings(Some(sec));
                            cx.notify();
                        }))
                        .relative()
                        .children(self.a11y.mark("wm-settings", tang_core::a11y::Role::Button, "Settings", tang_core::a11y::flag::CLICKABLE)))
                })
                .child(
                    popup::row(t, "wm-remove", popup::Row::new(popup::Glyph::Uninstall, "Remove").danger())
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            v.widget_menu = None;
                            match target {
                                None => {
                                    v.layout.home.wordmark_rows = 0;
                                    v.save_layout(cx);
                                }
                                Some(id) => v.remove_widget_with_undo(id, cx),
                            }
                            cx.notify();
                        }))
                        .relative()
                        .children(self.a11y.mark("wm-remove", tang_core::a11y::Role::Button, "Remove", tang_core::a11y::flag::CLICKABLE)),
                )
                .into_any_element(),
        ]
    }

    /// Drop target under `p` (window logical px).
    fn target_at(&self, p: gpui::Point<gpui::Pixels>) -> lay::Target {
        let g = self.geo;
        let (x, y): (f32, f32) = (p.x.into(), p.y.into());
        if y >= g.dock_top && y < g.pill_top {
            let r = (((g.dock_bottom - y).max(0.0) / g.dock_row_h).floor() as u32).min(self.layout.ws_dock(self.current_ws()).rows.saturating_sub(1));
            let k = (((x - g.x0) / g.slot_w).floor().max(0.0) as u32).min(self.layout.ws_dock(self.current_ws()).icons_per_row - 1);
            return lay::Target::Dock((r * self.layout.ws_dock(self.current_ws()).icons_per_row + k) as usize);
        }
        if y >= g.grid_y0 && y < g.dock_top && g.rows > 0 {
            // Rows counted up from the dock (the grid ends on it).
            let from_bottom = ((g.dock_top - y) / g.cell_h).floor() as u32;
            let row = g.rows.saturating_sub(1 + from_bottom.min(g.rows - 1));
            let col = (((x - g.x0) / g.cell_w).floor().max(0.0) as u32).min(g.cols - 1);
            return lay::Target::Home(lay::Pos { row, col });
        }
        lay::Target::Outside
    }

    fn drag_move(&mut self, p: gpui::Point<gpui::Pixels>) -> bool {
        let Some(d) = &mut self.drag else { return false };
        d.pos = p;
        if !d.lifted {
            // Spec Q: a shortcut held in the menu lifts in place; only leaving
            // the card starts pin-to-home. Released inside, it settles back.
            if matches!(d.item, Item::Shortcut(_)) {
                if let Some(m) = self.menu.as_ref().filter(|m| m.closing.is_none()) {
                    let card = m.card.get().map(|b| (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)));
                    if tang_ui::menu::shortcut_drag_in_card(card, (p.x.into(), p.y.into())) {
                        return false;
                    }
                }
            }
            let (dx, dy): (f32, f32) = ((p.x - d.start.x).into(), (p.y - d.start.y).into());
            if dx * dx + dy * dy < TOUCH_SLOP * TOUCH_SLOP {
                return false;
            }
            // Past the slop: the popup closes and the icon lifts.
            d.lifted = true;
            d.lifted_at = Some(Instant::now());
            let (lift_item, lift_from) = (d.item.clone(), d.from.clone());
            let ws = self.current_ws();
            self.drag_from_page = if matches!(lift_from, lay::Source::Home(_)) { self.layout.grid_index(ws) } else { None };
            self.drag_from_ws = matches!(lift_from, lay::Source::Home(_)).then_some(ws);
            self.chip_hover = Default::default();
            self.menu = None;
            self.folder_menu = None;
            if let Some(fid) = self.folder_open.clone() {
                // Launcher3: the folder stays open while the finger is in it
                // (its apps reorder on a rest) and closes FOLDER_EXIT after the
                // drag leaves; the app leaves the folder only if it lands outside.
                self.drag_from_folder = Some(fid);
                self.folder_drag = Some(FolderDrag { slot: None, outside_since: None, opened_from: None, join_at: None });
            }
            if self.drawer.pos > 0.0 || self.drawer.target > 0.0 {
                // Dragged out of the drawer: drop onto home.
                self.drawer = Spring::new(0.0, 0.0, 0.0);
                self.search.set_text("");
            }
            if !self.search.text().is_empty() || self.keyboard {
                // Dragged out of search results: show home to drop onto.
                self.search.set_text("");
                self.blur_field();
            }
            self.buzz(actions::Haptic::LongPress);
            self.drop_targets = self.targets_for(&lift_item, &lift_from);
        }
        // Inside the open folder ring the folder owns the drag.
        if self.folder_drag_move(p) {
            return true;
        }
        // Launcher3 `Workspace.onDragOver`: near an app's or folder's icon
        // centre (`mMaxDistanceForFolderCreation`) a drop makes / joins a
        // folder at once (FOLDER_CREATION_TIMEOUT 0); anywhere else over an
        // occupied cell the reorder alarm arms and the neighbours slide
        // aside after REORDER_TIMEOUT. Solved only when the cell changes or
        // the alarm fires, never per frame.
        let over = self.target_at(p);
        if self.icon_reorder.as_ref().is_some_and(|r| r.target != over) {
            self.icon_reorder_revert();
            self.icon_reorder = None;
        }
        let under = self.item_at(&over);
        let holds = under.as_ref().is_some_and(|it| match it {
            Item::App(a) => self.by_id.contains_key(a),
            Item::Folder(_) => true,
            _ => false,
        });
        let dragging_app = self.drag.as_ref().is_some_and(|d| matches!(&d.item, Item::App(a) if self.by_id.contains_key(a)));
        let source = self.is_drag_source(&over);
        let near = self.near_icon_centre(&over, p);
        if dragging_app && holds && !source && near {
            if self.folder_hover.as_ref().is_none_or(|(t, _)| *t != over) {
                self.folder_hover = Some((over.clone(), Instant::now()));
            }
        } else {
            self.folder_hover = None;
        }
        let in_zone = dragging_app && holds && near;
        if under.is_some() && !source && !in_zone && matches!(over, lay::Target::Home(_) | lay::Target::Dock(_)) {
            if self.icon_reorder.is_none() {
                self.icon_reorder = Some(IconReorder { target: over, since: Instant::now(), snap: None });
            }
        } else if self.icon_reorder.as_ref().is_some_and(|r| r.snap.is_none()) {
            // Alarm not fired yet and the cell no longer qualifies: disarm.
            self.icon_reorder = None;
        }
        // Held at a screen edge → flip to the neighbouring grid page (render ticks it).
        let x: f32 = p.x.into();
        let vw = self.geo.x0 * 2.0 + self.geo.cell_w * self.geo.cols as f32;
        let dir = if x < 24.0 { -1 } else if x > vw - 24.0 { 1 } else { 0 };
        match (dir, self.edge_hold) {
            (0, _) => self.edge_hold = None,
            (d, Some((h, _))) if h == d => {}
            (d, _) => self.edge_hold = Some((d, Instant::now())),
        }
        true
    }

    /// How many pages the dots show.
    fn dots_count(&self) -> usize {
        let av = self.availability();
        self.pager_state().0.iter().filter(|(_, k)| av.shows(k)).count()
    }

    /// The page dots' glass pill, one for every page: above the dock on a grid
    /// page, at the bottom of a page without one, and in between on the way
    /// (`grid`: 1 on a grid page, 0 on a special one). `a`: how much of it shows.
    fn dots_pill(&self, t: &tang_theme::Theme, grid: f32, a: f32, dy: f32, home_bottom: f32, low: f32, moving: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let special = self.special_page_shown();
        if a <= 0.0 || (!special && self.dots_count() < 2) { return None }
        let dock = self.layout.ws_dock(self.current_ws());
        let vw = self.geo.slot_w * dock.icons_per_row as f32;
        let icon = lay::dock_icon(vw / dock.icons_per_row.max(1) as f32);
        let rows = dock.rows as f32;
        let dock_el = rows * dock_row_height(icon) + (rows - 1.0).max(0.0) * DOCK_GAP + DOCK_PAD_TOP + dock_pad_bottom();
        // Until home has been laid out once there is no dock to stand on.
        let high = if self.geo.slot_w > 0.0 { home_bottom - dock_el - 4.0 - DOTS_H } else { low };
        let y = low + (high - low) * grid.clamp(0.0, 1.0) + dy;
        let glass = self.glass_menus();
        let radar = special && self.page_kind() == tang_core::pager::PageKind::Radar;
        // At rest only the paper lies under it. Over the map, and while pages pass
        // beneath, it is the menus' floating glass, which bends those too.
        let float = radar || moving;
        let out = self.home_glass.clone();
        Some(div().absolute().inset_0()
            // (The radar page has its own marker.)
            .when(glass && moving && !radar && self.folder_motion.is_none(), |d| d.children(self.float_marker()))
            .child(div().absolute().left_0().right_0().top(px(y)).flex().justify_center().opacity(a).child(
                div().relative().h(px(DOTS_H)).px(px(8.0)).rounded(px(DOTS_H / 2.0))
                    .when(glass, |d| d.child(canvas(|_, _, _| {}, move |b, _, _, _| {
                        let (x, y, w, h): (f32, f32, f32, f32) = (b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into());
                        let (gw, gh) = (w * a, h * a);
                        if gh > 4.0 { out.borrow_mut().push([x + (w - gw) / 2.0, y + (h - gh) / 2.0, gw, gh, if float { -gh / 2.0 } else { gh / 2.0 }, 0.0]) }
                    }).absolute().inset_0()))
                    .when(!glass, |d| d.bg(ca(t.surface(), 0xe6)))
                    .child(self.page_dots(t, cx)),
            ))
            .into_any_element())
    }

    /// A dot per page, all alike; the shown page's is a longer accent bar.
    /// During a swipe it passes on to the next page with the finger. Tapping a dot
    /// shows its page.
    fn page_dots(&self, t: &tang_theme::Theme, cx: &mut Context<Self>) -> AnyElement {
        let ws = self.current_ws();
        let Some(w) = self.layout.workspaces.get(ws) else { return div().into_any_element() };
        // The page on screen (special pages included), by index.
        let (_, shown) = self.pager_state();
        let cur = w.pages.iter().position(|p| p.id == shown).or(self.layout.grid_index(ws));
        let av = self.availability();
        // The page coming in, and how much of it shows.
        let vw = self.geo.slot_w * self.layout.ws_dock(ws).icons_per_row as f32 + 24.0;
        let off = self.page_offset_px(vw);
        let next = if off == 0.0 { None } else {
            self.page_neighbour(if off * self.page_dir() < 0.0 { tang_core::pager::Swipe::Left } else { tang_core::pager::Swipe::Right }).map(|(id, _)| (id, (off.abs() / vw).clamp(0.0, 1.0)))
        };
        // No node when the page on screen is not among the dots (hidden kind):
        // a guessed "Page 1 of N" would be wrong. The 12 dp row reaches 48 dp.
        // motion: static invisible a11y node, nothing drawn
        let ax = self.a11y.on().then(|| {
            let shown: Vec<_> = w.pages.iter().enumerate().filter(|(_, p)| av.shows(&tang_core::pager::PageKind::parse(&p.kind))).collect();
            let c = cur?;
            let n = shown.iter().position(|(i, _)| *i == c)? + 1;
            let kind = match w.pages[c].kind.as_str() {
                lay::PAGE_FEED => Some("Feed"),
                lay::PAGE_RECORDINGS => Some("Recordings"),
                _ => None,
            };
            Some(tang_core::a11y::page(n, shown.len(), kind))
        }).flatten().and_then(|text| self.a11y.mark_slop("page-dots", tang_core::a11y::Role::View, text, 0, 18.0));
        // Edge release: the shown page's dot wobbles (no haptic).
        let (wobble, moving) = self.edge_wobble_dx(self.motion_k(cx));
        if moving {
            self.icons_moving.set(true);
        }
        let dots: Vec<AnyElement> = w
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| av.shows(&tang_core::pager::PageKind::parse(&p.kind)))
            .map(|(i, p)| {
                let on = Some(i) == cur;
                // C11 (P10): colour and size tween between dots; A8: a new page's dot pops in (P8).
                let lv = self.tog(90, tkey(&p.id), on).clamp(0.0, 1.0);
                let lv = match &next {
                    Some((_, f)) if on => 1.0 - f,
                    Some((id, f)) if *id == p.id => *f,
                    Some(_) => 0.0,
                    None => lv,
                };
                let (born, _) = self.toggles.appear(&(91, tkey(&p.id)), Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
                if born < 1.0 {
                    self.icons_moving.set(true);
                }
                let (a, b) = (gpui::Rgba::from(ca(t.text(), 0x99)), gpui::Rgba::from(c(t.accent())));
                let col = gpui::Rgba { r: a.r + (b.r - a.r) * lv, g: a.g + (b.g - a.g) * lv, b: a.b + (b.b - a.b) * lv, a: a.a + (b.a - a.a) * lv };
                let born = born.max(0.0);
                let w = (8.0 + 16.0 * lv) * born;
                let pid = p.id.clone();
                let wob = if on { wobble } else { 0.0 };
                div()
                    .id(("page-dot", i))
                    .relative()
                    .left(px(wob))
                    .w(px(w + 12.0 * born))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().w(px(w)).h(px(8.0 * born)).rounded(px(4.0)).bg(col))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        v.go_page_animated(&pid);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        div().relative().h_full().flex().justify_center().items_center().children(dots).children(ax).into_any_element()
    }

    /// First manifest category keyword of an app (for folder names).
    fn app_category(&self, id: &AppId) -> Option<String> {
        let &i = self.by_id.get(id)?;
        self.apps[i].keywords.iter().find(|k| k.source == tang_core::Source::Category).map(|k| k.text.clone())
    }

    /// Item under a target (home: visual → data row; dock: slot).
    fn item_at(&self, t: &lay::Target) -> Option<Item> {
        let ws = self.current_ws();
        match t {
            lay::Target::Home(pos) => {
                self.layout.cells(ws).iter().find(|c| c.pos() == *pos).map(|c| c.item.clone())
            }
            lay::Target::Dock(i) => self.layout.ws_dock(self.current_ws()).get(*i).cloned(),
            _ => None,
        }
    }

    fn is_drag_source(&self, t: &lay::Target) -> bool {
        let Some(d) = &self.drag else { return false };
        match (t, &d.from) {
            (lay::Target::Home(vp), lay::Source::Home(p)) => vp.row == p.row && vp.col == p.col,
            (lay::Target::Dock(i), lay::Source::Dock(j)) => i == j,
            _ => false,
        }
    }

    /// Folder the drop would make / add to. The distance gate in
    /// `drag_move` is the only condition (Launcher3 FOLDER_CREATION_TIMEOUT = 0).
    fn folder_drop(&self) -> Option<(lay::Target, Item)> {
        let (t, _) = self.folder_hover.clone()?;
        let it = self.item_at(&t)?;
        match it {
            Item::Folder(_) => Some((t, it)),
            Item::App(ref a) if self.by_id.contains_key(a) => Some((t, it)),
            _ => None,
        }
    }

    /// Open ring's cached layout: centre, slots and the page's first app index.
    fn folder_ring_now(&self) -> Option<(tang_core::radial::Point, Vec<tang_core::radial::Slot>, usize)> {
        self.folder_open.as_ref()?;
        let m = self.folder_motion.as_ref().filter(|m| !m.closing)?;
        let l = m.layout.borrow();
        let (_, l) = l.as_ref()?;
        let page = m.page.min(l.pages.saturating_sub(1));
        Some((l.centre, l.slots.clone(), page * l.page_cap))
    }

    /// Drag over the open folder ring: track the slot under the finger and
    /// the exit timer. True while the finger is inside (home ignores it).
    fn folder_drag_move(&mut self, p: gpui::Point<gpui::Pixels>) -> bool {
        if self.folder_drag.is_none() {
            return false;
        }
        let Some((centre, slots, _)) = self.folder_ring_now() else {
            self.folder_drag = None;
            return false;
        };
        let (x, y): (f32, f32) = (p.x.into(), p.y.into());
        let d2 = |a: &tang_core::radial::Point| (a.x - x).powi(2) + (a.y - y).powi(2);
        let outer = slots.iter().map(|s| ((s.pos.x - centre.x).powi(2) + (s.pos.y - centre.y).powi(2)).sqrt()).fold(0.0f32, f32::max) + 48.0;
        let inside = d2(&centre).sqrt() <= outer;
        let fd = self.folder_drag.as_mut().unwrap();
        if !inside {
            fd.outside_since.get_or_insert_with(Instant::now);
            fd.slot = None;
            return false;
        }
        fd.outside_since = None;
        let near = slots.iter().enumerate().min_by(|a, b| d2(&a.1.pos).total_cmp(&d2(&b.1.pos))).map(|(i, _)| i);
        if let Some(k) = near {
            if fd.slot.is_none_or(|(s, _)| s != k) {
                fd.slot = Some((k, Instant::now()));
            }
        }
        self.folder_hover = None;
        self.edge_hold = None;
        true
    }

    /// Render tick for folder drags: hover-to-open (M5), in-folder reorder
    /// after the rest, close after the exit delay. True = keep ticking.
    fn folder_drag_tick(&mut self) -> bool {
        let Some(d) = self.drag.as_ref().filter(|d| d.lifted) else {
            self.folder_drag = None;
            return false;
        };
        let item = d.item.clone();
        // M5: a dragged app resting on a folder icon opens it.
        if self.folder_drag.is_none() {
            let Some((t, since)) = self.folder_hover.clone() else { return false };
            let Some(Item::Folder(fid)) = self.item_at(&t) else { return false };
            if !matches!(item, Item::App(_)) {
                return false;
            }
            if since.elapsed() < FOLDER_OPEN_DELAY {
                return true;
            }
            self.open_folder(&fid, None);
            self.folder_hover = None;
            self.folder_drag = Some(FolderDrag { slot: None, outside_since: None, opened_from: Some(t), join_at: None });
            return true;
        }
        let fd = self.folder_drag.as_ref().unwrap();
        if fd.outside_since.is_some_and(|t| t.elapsed() >= FOLDER_EXIT) {
            // Left the folder: it closes and the drag carries on over home.
            self.close_folder();
            self.folder_drag = None;
            return false;
        }
        let Some((k, since)) = fd.slot else { return fd.outside_since.is_some() };
        if since.elapsed() < FOLDER_REORDER_DELAY {
            return true;
        }
        let (Item::App(app), Some(fid)) = (item, self.folder_open.clone()) else { return false };
        let Some((_, slots, base)) = self.folder_ring_now() else { return false };
        let Some(f) = self.layout.folder(&fid) else { return false };
        if !f.apps.contains(&app) {
            // An app from outside joins on drop, in the slot it rests on.
            if let Some(fd) = self.folder_drag.as_mut() {
                fd.join_at = Some(base + k);
                fd.slot = None;
            }
            return false;
        }
        let to = (base + k).min(f.apps.len().saturating_sub(if f.apps.contains(&app) { 1 } else { 0 }));
        if f.apps.iter().position(|a| *a == app) == Some(to) || !f.apps.contains(&app) {
            // Members shift in place; an app from outside joins on drop.
            if let Some(fd) = self.folder_drag.as_mut() {
                fd.slot = None;
            }
            return false;
        }
        // Record where every app on this page is drawn now, so the ring slides.
        let old: Vec<AppId> = f.apps.clone();
        let mut slide = self.folder_slide.borrow_mut();
        let now = Instant::now();
        for (i, a) in old.iter().enumerate() {
            if let Some(sl) = i.checked_sub(base).and_then(|j| slots.get(j)) {
                slide.insert(a.clone(), ((sl.pos.x, sl.pos.y), now));
            }
        }
        drop(slide);
        if let Some(f) = self.layout.folder_mut(&fid) {
            f.apps.retain(|a| *a != app);
            f.apps.insert(to.min(f.apps.len()), app);
        }
        if let Some(fd) = self.folder_drag.as_mut() {
            fd.slot = None;
        }
        self.icons_moving.set(true);
        false
    }

    /// Centre of the icon drawn in a home cell / dock slot (window px).
    fn icon_centre(&self, t: &lay::Target) -> Option<(f32, f32, f32)> {
        let g = self.geo;
        match t {
            lay::Target::Home(p) => {
                let icon = lay::grid_icon_for(g.cell_w, g.cols);
                let full_top = g.dock_top - g.rows as f32 * g.cell_h;
                Some((g.x0 + (p.col as f32 + 0.5) * g.cell_w, full_top + p.row as f32 * g.cell_h + 4.0 + icon / 2.0, icon))
            }
            lay::Target::Dock(i) => {
                let ipr = self.layout.ws_dock(self.current_ws()).icons_per_row.max(1) as usize;
                let (r, k) = (i / ipr, i % ipr);
                Some((g.x0 + (k as f32 + 0.5) * g.slot_w, g.dock_bottom - (r as f32 + 0.5) * g.dock_row_h, lay::dock_icon(g.slot_w)))
            }
            lay::Target::Outside => None,
        }
    }

    /// Finger within Launcher3's folder-creation distance (0.55 × icon size)
    /// of the icon centre under `t`.
    fn near_icon_centre(&self, t: &lay::Target, p: gpui::Point<gpui::Pixels>) -> bool {
        let Some((cx, cy, icon)) = self.icon_centre(t) else { return false };
        let (x, y): (f32, f32) = (p.x.into(), p.y.into());
        lay::within_folder_distance((x - cx, y - cy), icon)
    }

    /// Finger centre in cells of the grid under `t` (home or dock), for the
    /// reorder's push direction (Launcher3 uses the drag view's centre).
    fn finger_cells(&self, t: &lay::Target, p: gpui::Point<gpui::Pixels>) -> Option<(f32, f32)> {
        let g = self.geo;
        let (x, y): (f32, f32) = (p.x.into(), p.y.into());
        match t {
            lay::Target::Home(_) if g.cell_w > 0.0 && g.cell_h > 0.0 => {
                let full_top = g.dock_top - g.rows as f32 * g.cell_h;
                Some(((x - g.x0) / g.cell_w, (y - full_top) / g.cell_h))
            }
            // Dock rows count up from the pill (row 0 = bottom).
            lay::Target::Dock(_) if g.slot_w > 0.0 && g.dock_row_h > 0.0 => Some(((x - g.x0) / g.slot_w, (g.dock_bottom - y) / g.dock_row_h)),
            _ => None,
        }
    }

    /// Reorder alarm fired: push the neighbours aside as a preview (not
    /// saved; the FLIP animates it). Solved once, with the finger now.
    fn icon_reorder_fire(&mut self) {
        let Some(d) = self.drag.as_ref().filter(|d| d.lifted) else { return };
        let Some(r) = self.icon_reorder.as_ref().filter(|r| r.snap.is_none()) else { return };
        let (target, pos, from) = (r.target.clone(), d.pos, d.from.clone());
        let centre = self.finger_cells(&target, pos);
        let ws = self.current_ws();
        let Some(pi) = self.layout.grid_index(ws) else { return };
        let same_page = self.drag_from_ws.is_none_or(|w| w == ws) && self.drag_from_page.is_none_or(|sp| sp == pi);
        let g = self.geo;
        let Some(snap) = lay::apply_reorder_preview(&mut self.layout, ws, &from, same_page, &target, centre, g.cols.max(1), g.rows) else { return };
        if let Some(r) = self.icon_reorder.as_mut() {
            r.snap = Some(snap);
        }
        self.icons_moving.set(true);
    }

    /// Put an applied reorder preview back (icons FLIP home).
    fn icon_reorder_revert(&mut self) {
        let Some(snap) = self.icon_reorder.as_mut().and_then(|r| r.snap.take()) else { return };
        snap.restore(&mut self.layout);
        self.icons_moving.set(true);
    }

    /// A drag cut off without a drop (HOME, lock, app switch, menu): undo
    /// any live reorder preview and forget the hover state, so the dragged
    /// app never goes missing and a stale snapshot never comes back later.
    fn drag_abort(&mut self) {
        self.icon_reorder_revert();
        self.icon_reorder = None;
        self.folder_hover = None;
        self.drag = None;
    }

    /// Flip the shown grid page while dragging; past the last page a new
    /// empty one opens (Pixel), and an unused new page goes away on drop.
    /// The workspace's home page id when another page is showing.
    fn back_to_home_page(&self) -> Option<String> {
        let w = self.layout.workspaces.get(self.current_ws())?;
        let home = w.pages.get(w.home_page as usize)?.id.clone();
        let (_, cur) = self.pager_state();
        (cur != home).then_some(home) // motion: static (go_page_animated slides)
    }

    fn flip_page(&mut self, dir: i32) {
        self.icon_reorder_revert();
        self.icon_reorder = None;
        let ws = self.current_ws();
        let Some(cur) = self.layout.grid_index(ws) else { return };
        let next = match self.layout.workspaces[ws].next_grid(cur, dir) {
            Some(n) => Some(n),
            // Launcher3 `addExtraEmptyScreenOnDrag`: unless the dragged item
            // is this last page's only occupant (widgets count too).
            None if dir > 0 && self.page_holds_more_than_drag(ws) => {
                let i = self.layout.workspaces[ws].insert_grid_after(cur);
                self.drag_new_pages.push((ws, self.layout.workspaces[ws].pages[i].id.clone()));
                Some(i)
            }
            None => None,
        };
        if let Some(n) = next {
            // Through go_page (leave hooks, haptic); an adjacent page slides
            // under the dragged icon on PAGE, a farther one snaps.
            let id = self.layout.workspaces[ws].pages[n].id.clone();
            self.go_page_animated(&id);
            if self.layout.grid_index(ws) != Some(n) {
                self.layout.current_page = Some(n);
                self.page_snap();
            }
            // A hover from the old page means nothing here.
            self.folder_hover = None;
            self.icon_reorder_revert();
            self.icon_reorder = None;
        }
    }

    /// The workspace holds something besides this drag on its grid.
    ///
    /// Launcher3 `addExtraEmptyScreenOnDrag` reads the drag SOURCE's
    /// CellLayout — its children minus the lifted view, widgets included —
    /// never the shown screen. Checking the shown page stalls box 169's
    /// repeat turns: once a turn opens an empty page (insert_grid_after),
    /// that page holds nothing besides the drag and every further turn is
    /// refused. Off-grid sources (dock, external) and drags from another
    /// workspace have no grid source here; they keep the old rule where the
    /// shown page decides.
    fn page_holds_more_than_drag(&self, ws: usize) -> bool {
        let src = self.drag.as_ref().and_then(|d| match d.from {
            lay::Source::Home(p) if self.drag_from_ws.is_none_or(|w| w == ws) => Some((self.drag_from_page, p)),
            _ => None,
        });
        match src {
            Some((Some(pi), pos)) => {
                let rest = self
                    .layout
                    .workspaces
                    .get(ws)
                    .and_then(|w| w.pages.get(pi))
                    .map_or(0, |pg| pg.cells.iter().filter(|c| c.pos() != pos).count());
                rest > 0 || !self.layout.page_widgets(ws).is_empty()
            }
            _ => {
                let others = self.layout.cells(ws).len();
                others > 0 || !self.layout.page_widgets(ws).is_empty()
            }
        }
    }

    fn targets_for(&self, item: &Item, from: &lay::Source) -> Vec<DropTarget> {
        let mut v = vec![];
        // Launcher3: Remove for anything placed, folder apps included.
        if !matches!(from, lay::Source::External) || self.drag_from_folder.is_some() {
            v.push(DropTarget::Remove);
        }
        if let Item::App(id) = item {
            if let Some(&i) = self.by_id.get(id) {
                let r = &self.raw[i];
                if r.flags & tang_android_bridge::raw::FLAG_SYSTEM == 0 && actions::can_uninstall(r) {
                    v.push(DropTarget::Uninstall);
                }
            }
        }
        v
    }

    /// Drop targets (Pixel-style, bottom): over the command bar, which
    /// fades out while they show. Below the dock band, so dock drops keep
    /// their whole row. (top, bottom) in window px.
    fn bar_span(&self) -> (f32, f32) {
        let top = self.geo.pill_top.max(self.geo.dock_bottom) - 4.0;
        (top, top + 64.0)
    }

    fn bar_target_at(&self, p: gpui::Point<gpui::Pixels>, vw: f32) -> Option<DropTarget> {
        let (t, b) = self.bar_span();
        let (x, y): (f32, f32) = (p.x.into(), p.y.into());
        if self.drop_targets.is_empty() || y < t || y >= b {
            return None;
        }
        let n = self.drop_targets.len();
        let k = ((x / vw) * n as f32).floor().clamp(0.0, (n - 1) as f32) as usize;
        Some(self.drop_targets[k])
    }

    fn drop_bar_view(&self, vw: f32) -> Option<AnyElement> {
        // B13: the bar's targets come from its presence (kept through the exit).
        let targets = self.fx.drop_bar.drawn()?;
        let t = self.themes.active();
        let (top, bottom) = self.bar_span();
        let pos = self.drag.as_ref().filter(|d| d.lifted).map(|d| d.pos).or(self.wdrag.as_ref().filter(|d| d.lifted).map(|d| d.pos));
        let hover = pos.and_then(|p| self.bar_target_at(p, vw));
        // Entering a target ticks (Pixel); leaving is silent.
        if hover != self.bar_hover.replace(hover) && hover.is_some() {
            self.buzz(actions::Haptic::ClockTick);
        }
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(top))
                .h(px(bottom - top))
                .flex()
                .children(targets.iter().map(|k| {
                    // P10: the hover tint tweens (accent for Remove, danger for Uninstall).
                    let on = self.tog(250, tkey(*k as u8), hover == Some(*k)).clamp(0.0, 1.0);
                    let (glyph, label, hot) = match k {
                        DropTarget::Remove => (tang_ui::glyph::Glyph::Close, "Remove", t.accent()),
                        DropTarget::Uninstall => (tang_ui::glyph::Glyph::Uninstall, "Uninstall", t.danger()),
                    };
                    let (a, b) = (gpui::Rgba::from(c(t.text())), gpui::Rgba::from(c(hot)));
                    let col = gpui::Rgba { r: a.r + (b.r - a.r) * on, g: a.g + (b.g - a.g) * on, b: a.b + (b.b - a.b) * on, a: 1.0 };
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .text_color(col)
                        .child(tang_ui::glyph::glyph(glyph, col))
                        .child(div().ty(Type::P).child(label))
                }))
                .into_any_element(),
        )
    }

    fn drag_end(&mut self, p: Option<gpui::Point<gpui::Pixels>>, cx: &mut Context<Self>) {
        // motion: static (the drop lands via home_cells.mute + the icon settle moment: C15)
        let Some(d) = self.drag.take() else { return };
        // A reorder preview is only a preview: the drop re-solves from the
        // real layout with the finger's final position (Launcher3 re-runs
        // the reorder on drop).
        self.icon_reorder_revert();
        self.icon_reorder = None;
        // C15: the dropped item lands where the finger left it (no FLIP from its old cell).
        self.home_cells.mute(d.item.clone());
        self.dock_cells.mute(d.item.clone());
        self.edge_hold = None;
        let src_page = self.drag_from_page.take();
        let src_ws = self.drag_from_ws.take();
        self.chip_hover = Default::default();
        let Some(p) = p.filter(|_| d.lifted) else {
            // Cancelled: back to the workspace + page the icon came from, then
            // drop unused new pages.
            self.back_to_drag_source(src_ws, src_page);
            return;
        };
        // Lifted on one grid page (or workspace), dropped on another.
        let ws0 = self.current_ws();
        let cross = matches!(d.from, lay::Source::Home(_))
            && src_page.is_some()
            && (src_ws.is_some_and(|s| s != ws0) || src_page != self.layout.grid_index(ws0));
        let src_ws_i = src_ws.unwrap_or(ws0);
        let remove_at_source = |v: &mut Self| {
            if let (Some(sp), lay::Source::Home(pos)) = (src_page, &d.from) {
                if let Some(page) = v.layout.workspaces.get_mut(src_ws_i).and_then(|w| w.pages.get_mut(sp)) {
                    page.cells.retain(|c| !(c.pos() == *pos && c.item == d.item));
                }
            }
        };
        let from_folder = self.drag_from_folder.take();
        let mut fdrop = self.folder_drop();
        let mut join_at = None;
        self.folder_hover = None;
        if let Some(fd) = self.folder_drag.take() {
            let inside = fd.outside_since.is_none() && self.folder_open.is_some();
            if inside {
                let fid = self.folder_open.clone().unwrap();
                if from_folder.as_deref() == Some(fid.as_str()) {
                    // Dropped back inside its own folder: the order it shows stays.
                    self.drop_targets.clear();
                    self.buzz(actions::Haptic::Confirm);
                    self.save_layout(cx);
                    return;
                }
                // Opened by hovering (M5): joins the folder like a drop on its icon.
                if let Some(t) = fd.opened_from {
                    fdrop = Some((t, Item::Folder(fid)));
                    // In the slot under the finger (the current one if the
                    // rest timer hasn't run yet).
                    let now_at = self.folder_ring_now().and_then(|(_, _, base)| fd.slot.map(|(k, _)| base + k));
                    join_at = now_at.or(fd.join_at);
                }
            }
        }
        if let (Some((target, target_item)), Item::App(app)) = (fdrop, d.item.clone()) {
            // Make a folder (held over an app) or add to one.
            let ws = self.current_ws();
            if cross {
                remove_at_source(self);
            } else {
                match &d.from {
                    lay::Source::Home(pos) => self.layout.cells_mut(ws).retain(|c| c.pos() != *pos),
                    lay::Source::Dock(j) => {
                        self.layout.ws_dock_mut(self.current_ws()).take(*j);
                    }
                    _ => {}
                }
            }
            if let Some(src) = &from_folder {
                if let Some(f) = self.layout.folder_mut(src) {
                    f.apps.retain(|x| *x != app);
                }
            }
            match target_item {
                Item::Folder(fid) => {
                    if let Some(f) = self.layout.folder_mut(&fid) {
                        if !f.apps.contains(&app) {
                            f.insert_app(app.clone(), join_at);
                        }
                    }
                }
                Item::App(other) => {
                    let cats: Vec<Option<String>> = [&other, &app].iter().map(|a| self.app_category(a)).collect();
                    let name = lay::default_folder_name(&cats);
                    let fid = self.layout.make_folder(&name, vec![other.clone(), app.clone()]);
                    let new = Item::Folder(fid);
                    let old = Item::App(other);
                    // Found by identity (the target's own slot / cell).
                    match target {
                        lay::Target::Dock(_) => {
                            if let Some(s) = self.layout.ws_dock_mut(self.current_ws()).items_mut().find(|s| **s == old) {
                                *s = new;
                            }
                        }
                        _ => {
                            if let Some(c) = self.layout.cells_mut(ws).iter_mut().find(|c| c.item == old) {
                                c.item = new;
                            }
                        }
                    }
                }
                _ => {}
            }
            self.layout.dissolve_small_folders();
            self.buzz(actions::Haptic::Confirm);
            self.save_layout(cx);
            return;
        }
        let vw = self.geo.x0 * 2.0 + self.geo.cell_w * self.geo.cols as f32;
        if let Some(k) = self.bar_target_at(p, vw) {
            let ws = self.current_ws();
            match k {
                DropTarget::Remove => {
                    let before = self.layout.clone();
                    if cross {
                        remove_at_source(self);
                    } else {
                        match &d.from {
                            lay::Source::Home(pos) => self.layout.cells_mut(ws).retain(|c| c.pos() != *pos),
                            lay::Source::Dock(i) => {
                                self.layout.ws_dock_mut(self.current_ws()).take(*i);
                            }
                            _ => {}
                        }
                    }
                    if let (Some(src), Item::App(a)) = (&from_folder, &d.item) {
                        self.layout.take_from_folder(src, a);
                    }
                    self.removed_with_undo(before, vec![], cx);
                }
                DropTarget::Uninstall => {
                    if let Item::App(id) = &d.item {
                        if let Some(r) = self.by_id.get(id).map(|&i| self.raw[i].clone()) {
                            actions::uninstall(&r);
                        }
                    }
                }
            }
            self.drop_targets.clear();
            self.buzz(actions::Haptic::Confirm);
            return;
        }
        self.drop_targets.clear();
        let (cols, rows) = (self.geo.cols.max(1), self.geo.rows);
        // Cross-page: drop as a new item here; it leaves its source page on Confirm.
        let mut from = if cross { lay::Source::External } else { d.from.clone() };
        // From search: an app already on home moves rather than duplicates.
        if from == lay::Source::External && !cross {
            let ws = self.current_ws();
            if let Some(c) = self.layout.cells(ws).iter().find(|c| c.item == d.item) {
                from = lay::Source::Home(c.pos());
            } else if let Some(i) = self.layout.ws_dock(self.current_ws()).position(&d.item) {
                from = lay::Source::Dock(i);
            }
        }
        let to = self.target_at(p);
        let ws = self.current_ws();
        // Off the grid is a failed drop for every item, shortcuts included
        // (Launcher3: removal only through the Remove target).
        let centre = self.finger_cells(&to, p);
        let cells = std::mem::take(self.layout.cells_mut(ws));
        let (from, to) = (from, to);
        let mut cells = lay::with_widget_blocks(&cells, &self.layout.page_widgets(ws), cols, None);
        let fb = lay::drop_item_at(&mut cells, self.layout.ws_dock_mut(self.current_ws()), cols, rows, d.item.clone(), from, to.clone(), centre);
        lay::strip_widget_blocks(&mut cells);

        *self.layout.cells_mut(ws) = cells;
        log::info!("drop {:?} -> {to:?}: {fb:?}", d.item);
        let dropped = match &d.item { Item::App(a) => Some(a.clone()), _ => None };
        match fb {
            lay::Feedback::Confirm => {
                self.buzz(actions::Haptic::Confirm);
                if cross {
                    remove_at_source(self);
                }
                if let (Some(src), Item::App(a)) = (&from_folder, &d.item) {
                    if let Some(f) = self.layout.folder_mut(src) {
                        f.apps.retain(|x| x != a);
                    }
                    self.layout.dissolve_small_folders();
                }
                // A page the drag opened but didn't use goes away again.
                let ws = self.current_ws();
                if let Some(cur) = self.layout.grid_index(ws) {
                    self.prune_drag_pages(ws, cur);
                }
                self.save_layout(cx);
                if let Some(a) = dropped {
                    self.icon_moments.entry(a).or_default().settle = Some(Instant::now());
                }
            }
            lay::Feedback::Reject => {
                self.buzz(actions::Haptic::Reject);
                // The icon springs back to its workspace and page.
                self.back_to_drag_source(src_ws, src_page);
                if let Some(a) = dropped {
                    self.icon_moments.entry(a).or_default().reject = Some(Instant::now());
                }
            }
        }
    }

    /// Drop the grid pages this drag opened but didn't use. `keep` is the
    /// page to stay on in `ws` (the current workspace); pages opened in
    /// another workspace are pruned there, keeping its home grid.
    fn prune_drag_pages(&mut self, ws: usize, keep: usize) {
        // Page ids are unique per workspace only: prune each workspace's own.
        let made = std::mem::take(&mut self.drag_new_pages);
        let widgets = self.layout.widgets.clone();
        // Stay on `keep` even when this workspace opened no pages.
        self.layout.current_page = Some(keep);
        let mut owners: Vec<usize> = made.iter().map(|(w, _)| *w).collect();
        owners.sort_unstable();
        owners.dedup();
        for owner in owners {
            let ids: Vec<String> = made.iter().filter(|(w, _)| *w == owner).map(|(_, id)| id.clone()).collect();
            let def = self.layout.default_workspace();
            // Widget pages only exist in the default workspace.
            let _ = def;
            // Pages of this workspace that hold widgets (computed before the &mut).
            let wpages: Vec<String> = self.layout.workspaces.get(owner).map_or(vec![], |w| w.pages.iter().map(|p| p.id.clone()).collect())
                .into_iter().filter(|pid| widgets.iter().any(|w| self.layout.widget_on(w, owner, pid))).collect();
            let has = |id: &str| wpages.iter().any(|p| p == id);
            if owner == ws {
                let k = self.layout.workspaces[ws].prune_pages(&ids, keep, has);
                self.layout.current_page = Some(k);
            } else if let Some(w) = self.layout.workspaces.get_mut(owner) {
                let home = w.home_grid().unwrap_or(0);
                w.prune_pages(&ids, home, has);
            }
        }
        // Launcher3 `stripEmptyScreens`: any grid page the drag left empty
        // goes too (not just ones it opened), in this workspace and the one
        // the icon came from. Its dot shrinks away (page dots animate).
        let mut wss = vec![ws];
        if let Some(src) = self.drag_from_ws.filter(|s| *s != ws) {
            wss.push(src);
        }
        for owner in wss {
            let wpages: Vec<String> = self.layout.workspaces.get(owner).map_or(vec![], |w| w.pages.iter().map(|p| p.id.clone()).collect())
                .into_iter().filter(|pid| widgets.iter().any(|w| self.layout.widget_on(w, owner, pid))).collect();
            let has = |id: &str| wpages.iter().any(|p| p == id);
            if owner == ws {
                let cur = self.layout.current_page.unwrap_or(keep);
                let k = self.layout.workspaces[ws].strip_empty_pages(cur, has);
                self.layout.current_page = Some(k);
            } else if let Some(w) = self.layout.workspaces.get_mut(owner) {
                let home = w.home_grid().unwrap_or(0);
                w.strip_empty_pages(home, has);
            }
        }
    }

    /// Cancel / reject: show the source workspace and page again, then prune.
    fn back_to_drag_source(&mut self, src_ws: Option<usize>, src_page: Option<usize>) {
        if let Some(s) = src_ws.filter(|&s| s != self.current_ws() && s < self.layout.workspaces.len()) {
            self.switch_workspace(s);
        }
        let ws = self.current_ws();
        if let Some(keep) = src_page.or(self.layout.grid_index(ws)) {
            self.prune_drag_pages(ws, keep);
        }
    }

    /// Haptic feedback unless turned off in Home settings.
    fn buzz(&self, k: actions::Haptic) {
        if self.layout.home.haptics {
            actions::haptic_kind(k);
        }
    }

    /// Apply a Grid columns change; asks first when pins would be dropped.
    fn set_columns(&mut self, cols: u32, cx: &mut Context<Self>) {
        if self.layout.read_only {
            return;
        }
        // Portrait grid rows for the NEW column count, from the portrait
        // grid's stable inputs (landscape shows fewer rows of the same
        // layout and must never shrink or move anything). Unknown (launched
        // sideways): the setting changes and is saved now; the regrid waits
        // for the first settled portrait frame (`regrid_from`, kept across
        // an app kill).
        let Some(pg) = self.portrait else {
            log::info!("columns {} → {cols}: regrid deferred to the first portrait frame", self.layout.columns);
            self.layout.defer_columns(cols);
            self.save_layout(cx);
            return;
        };
        // Launcher3 grid migration over every grid page of every workspace:
        // widgets keep their spot (pulled in from the edges, else the
        // nearest free span, else a new page), icons stay put unless a
        // widget now covers them or they fell off the grid.
        self.regrid(cols, pg.rows(cols), cx);
    }

    /// Run `Layout::regrid`: nothing is unpinned; what doesn't fit moves
    /// to the page on its right (or a new one there). Pins FLIP to their
    /// new cells through the home cells' motion.
    fn regrid(&mut self, cols: u32, rows: u32, cx: &mut Context<Self>) {
        let r = self.layout.regrid(cols, rows);
        if !r.adopted.is_empty() || !r.orphaned.is_empty() {
            log::warn!("columns {cols}: orphan widgets adopted {:?}, left without a grid page {:?}", r.adopted, r.orphaned);
        }
        if !r.moved_to_new_page.is_empty() || !r.new_pages.is_empty() {
            log::info!("columns {cols}: widgets {:?} moved right, new pages {:?}", r.moved_to_new_page, r.new_pages);
            actions::toast("No room on that page, so the gang moved right. Bang!");
        }
        self.save_layout(cx);
    }

    /// Dock density is a grid size change: apps keep their cell; any whose
    /// cell is gone moves to home's shown page, then the pages to its right
    /// (or a new one there). Never unpins, never refuses.
    fn set_dock(&mut self, icons: u32, rows: u32, cx: &mut Context<Self>) {
        let ws = self.layout.default_workspace();
        let (cols, hrows) = (self.geo.cols.max(1), self.geo.rows.max(1));
        let new = self.layout.set_dock_density(ws, cols, hrows, icons, rows);
        if !new.is_empty() {
            actions::toast("No room on home, so the gang moved right. Bang!");
        }
        self.icons_moving.set(true);
        self.save_layout(cx);
    }

    fn unhide(&mut self, entry: &str) {
        let path = self.paths.config.clone();
        let Ok(text) = std::fs::read_to_string(&path) else { return actions::toast("Well, hell. Couldn't read config.toml.") };
        match tang_core::menu::remove_hidden(&text, entry) {
            Ok(Some(new)) => {
                let tmp = tang_core::config_tmp(&path);
                if std::fs::write(&tmp, new).and_then(|_| std::fs::rename(&tmp, &path)).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                    return actions::toast("Well, hell. Couldn't write config.toml.");
                }
                log::info!("unhidden: {entry}");
                self.reload_config_if_changed();
                self.rebuild(false);
            }
            Ok(None) => {}
            Err(_) => actions::toast("Couldn't unhide that thang. Edit search.hidden in config.toml by hand."),
        }
    }

    /// Paper look with floating glass: menus are glass the renderer draws over
    /// home (bumps and all), not opaque cards.
    fn glass_menus(&self) -> bool {
        emboss_proto::on() && gpui_wgpu::emboss::float_ok()
    }

    /// A menu's card: floating glass in the paper look (its shape goes to the
    /// renderer at paint), else the plain card.
    fn menu_card(&self, t: &tang_theme::Theme) -> gpui::Div {
        if !self.glass_menus() {
            return tang_ui::card(t);
        }
        tang_ui::card(t)
    }

    /// A screen over home with its own paper: first child of the screen. What
    /// was under it takes its shapes along (home fades out meanwhile).
    fn own_sheet(&self) -> AnyElement {
        let (cards, pills, glass) = (self.paper_cards.clone(), self.paper_pills.clone(), self.home_glass.clone());
        let on = self.glass_menus();
        div().absolute().size_0().child(canvas(|_, _, _| {}, move |_, _, _, _| {
            if on {
                cards.borrow_mut().clear();
                pills.borrow_mut().clear();
                glass.borrow_mut().clear();
                gpui_wgpu::emboss::clear_topo();
            }
        }).absolute().size_0()).child(tang_ui::skin::on_surface(tang_ui::skin::Surface::Paper)).into_any_element()
    }

    /// A full screen with its own paper is open over home.
    fn page_over(&self) -> bool {
        self.settings_open || self.rec.open || self.edit.screen.is_some() || self.widget_picker.is_some()
    }

    /// The marker the renderer copies the frame at to draw floating glass:
    /// put it just before a glass menu so the glass goes over everything else.
    fn float_marker(&self) -> Option<AnyElement> {
        self.glass_menus().then(|| {
            let [h, s, l] = gpui_wgpu::emboss::FLOAT_MARK;
            div().absolute().inset_0().bg(gpui::Hsla { h: 0.0, s: 0.0, l: 0.5, a: 0.004 }).border_1().border_color(gpui::Hsla { h, s, l, a: 0.004 }).child(tang_ui::skin::on_surface(tang_ui::skin::Surface::Glass)).into_any_element()
        })
    }

    fn home_menu_view(&self, vw: f32, vh: f32, bottom: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(m) = &self.home_menu else { return vec![] };
        let t = self.themes.active();
        let w = 256.0;
        let x = (f32::from(m.at.x) - w / 2.0).clamp(12.0, vw - w - 12.0);
        // Keep the whole card above the gesture bar: 8 fixed rows, plus Feed
        // when it's off and the workspace chips when there are several.
        let rows = 8 + usize::from(!self.layout.home.feed) + usize::from(self.layout.workspaces.len() > 1);
        let h = rows as f32 * popup::ROW_HIT + 8.0 + if self.layout.workspaces.len() > 1 { 8.0 } else { 0.0 };
        let y = (f32::from(m.at.y) - 128.0).min(vh - bottom - h - 12.0).max(40.0);
        use tang_core::a11y::{self as ax, flag as axf, Role as AxRole};
        // The row's spoken label is its visible text (one constant for both).
        let item = |id: &'static str, g: popup::Glyph, label: &'static str| {
            popup::row(t, id, popup::Row::new(g, label)).relative().children(self.a11y.mark(id, AxRole::Button, label, axf::CLICKABLE))
        };
        // Phase 6: 'Add: …' rows (accent + glyph) only for removed widgets.
        let _add = |id: &'static str, label: &'static str| {
            div().id(id).h(px(48.0)).px_4().flex().items_center().gap_3().active(|d| d.bg(c(popup::muted(t))))
                .child(div().w(px(16.0)).ty(Type::H3).text_color(c(t.accent())).child("+"))
                .child(div().text_color(c(t.text())).child(label))
        };
        vec![
            div()
                .id("home-menu-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .children(self.a11y.mark(crate::a11y::SCRIM, AxRole::Button, ax::CLOSE_MENU, axf::DISMISSABLE))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.home_menu = None;
                    cx.notify();
                }))
                .into_any_element(),
        ].into_iter().chain(self.float_marker()).chain([
            self.menu_card(t)
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .py_1()
                .flex()
                .flex_col()
                .occlude()
                .children(self.a11y.mark("home-menu-pane", AxRole::Pane, ax::HOME_MENU, 0))
                // Workspaces header; its edit icon opens Edit workspaces.
                .child(
                    div().pl_4().pr_1().h(px(popup::ROW_HIT)).flex().items_center().justify_between()
                        .child(div().ty(Type::Label).text_color(c(t.text_dim())).child("WORKSPACES"))
                        .child(self.icon_btn("hm-workspaces", "", ax::HM_WORKSPACES, tang_ui::glyph::Glyph::Edit, t.text(), popup::ROW_HIT).on_click(cx.listener(|v, _, _w, cx| {
                            v.home_menu = None;
                            v.edit.screen = Some(edit_view::Edit::Workspaces);
                            cx.notify();
                        }))),
                )
                // Workspace switcher: the pill tab, when there are several.
                .when(self.layout.workspaces.len() > 1, |d| {
                    let cur = self.current_ws();
                    let order = self.layout.workspace_order();
                    let of = order.len();
                    // Pill tab (as the app menu's Actions / Permissions): a
                    // muted track of equal segments, the current one on the
                    // inverted pill.
                    let seg_h = 32.0;
                    let glass = self.glass_menus();
                    let out = self.home_glass.clone();
                    let tabs = order.into_iter().enumerate().map(|(n, i)| {
                        let on = i == cur;
                        div()
                            .id(("hm-ws", i))
                            .relative()
                            // Sized to its name, sharing spare width when
                            // all fit; never squeezed (the track scrolls).
                            .flex_grow(1.0)
                            .flex_shrink_0()
                            .h(px(seg_h))
                            .px_3()
                            .rounded(px(seg_h / 2.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .ty(Type::P)
                            .when(on && !glass, |d| d.bg(c(t.text())).text_color(c(t.bg())))
                            // Glass: the current tab is a raised glass pill in the well.
                            .when(on && glass, |d| {
                                let out = out.clone();
                                d.text_color(c(t.text())).child(canvas(|_, _, _| {}, move |b, _, window, _| {
                                    // Unclipped: the renderer trims it to the well's shape.
                                    let _ = window;
                                    out.borrow_mut().push([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into(), seg_h / 2.0, -2.0]);
                                }).absolute().inset_0())
                            })
                            .when(!on, |d| d.text_color(c(t.text())).active(|d| d.opacity(0.7)))
                            .child(div().whitespace_nowrap().child(self.layout.workspaces[i].name.clone()))
                            // 48 dp hit (and node) around the 32 dp segment.
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(-(popup::ROW_HIT - seg_h) / 2.0))
                                    .bottom(px(-(popup::ROW_HIT - seg_h) / 2.0))
                                    .children(self.a11y.mark(format!("hm-ws/{i}"), AxRole::Button, ax::tab(&self.layout.workspaces[i].name, n + 1, of), axf::CLICKABLE | if on { axf::SELECTED } else { 0 })),
                            )
                            .on_click(cx.listener(move |v, _, _w, cx| {
                                v.home_menu = None;
                                v.switch_workspace(i);
                                cx.notify();
                            }))
                    });
                    d.child(
                            div().h(px(popup::ROW_HIT + 8.0)).px_3().flex().items_center().child(
                                {
                                    // Overflow: the track scrolls sideways; a fade marks
                                    // each edge with more beyond it.
                                    let off = -f32::from(self.ws_tabs_scroll.offset().x);
                                    let max = f32::from(self.ws_tabs_scroll.max_offset().x);
                                    let muted = popup::muted(t);
                                    let fade = |angle: f32, a: f32| {
                                        let solid: gpui::Hsla = gpui::Rgba::from(tang_ui::ca(muted, (0xff as f32 * a) as u8)).into();
                                        let clear: gpui::Hsla = gpui::Rgba::from(tang_ui::ca(muted, 0x00)).into();
                                        div().absolute().top_0().bottom_0().w(px(24.0)).bg(gpui::linear_gradient(angle, gpui::linear_color_stop(solid, 0.0), gpui::linear_color_stop(clear, 1.0)))
                                    };
                                    let (fl, fr) = ((off / 16.0).clamp(0.0, 1.0), ((max - off) / 16.0).clamp(0.0, 1.0));
                                    let gap = if glass { 6.0 } else { 2.0 };
                                    let r = (seg_h + gap * 2.0) / 2.0;
                                    let glass = self.glass_menus();
                                    let out = self.home_glass.clone();
                                    div().relative().w_full().h(px(seg_h + gap * 2.0)).rounded(px(r)).when(!glass, |d| d.bg(c(muted))).overflow_hidden()
                                        // Glass: an inset well pressed into the menu's glass.
                                        .when(glass, |d| d.child(canvas(|_, _, _| {}, move |b, _, _, _| {
                                            out.borrow_mut().push([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into(), r, -1.0]);
                                        }).absolute().inset_0()))
                                        // Labels clip where the well's rim begins, so they slip under the glass.
                                        .child(div().absolute().top_0().bottom_0().left(px(gap)).right(px(gap)).overflow_hidden().child(div().id("hm-ws-tabs").size_full().py(px(gap)).flex().overflow_x_scroll().track_scroll(&self.ws_tabs_scroll).on_scroll_wheel(cx.listener(|_, _: &ScrollWheelEvent, _w, cx| cx.notify())).children(tabs)))
                                        // motion: static (edge fades follow the scroll offset frame by frame)
                                        // Glass: the well's rounded ends shade what scrolls under
                                        // them, pill and labels alike (a dark fade over both).
                                        .when(glass, |d| {
                                            let shade = |angle: f32, frac: f32| {
                                                let solid: gpui::Hsla = gpui::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.32 }.into();
                                                let clear: gpui::Hsla = gpui::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }.into();
                                                // Full width, rounded like the well (a narrow strip
                                                // can't hold the corner radius and reads square).
                                                div().absolute().inset_0().rounded(px(r)).bg(gpui::linear_gradient(angle, gpui::linear_color_stop(solid, 0.0), gpui::linear_color_stop(clear, frac)))
                                            };
                                            // All four lips shade what's inside (floor, pill, labels).
                                            let (sw, sh) = (18.0 / (w - 24.0), 10.0 / (seg_h + gap * 2.0));
                                            d.child(shade(90.0, sw)).child(shade(270.0, sw)).child(shade(180.0, sh)).child(shade(0.0, sh))
                                        })
                                        .when(!glass && fl > 0.0, |d| d.child(fade(90.0, fl).left_0().rounded_l(px(r))))
                                        // motion: static (edge fades follow the scroll offset frame by frame)
                                        .when(!glass && fr > 0.0, |d| d.child(fade(270.0, fr).right_0().rounded_r(px(r))))
                                },
                            ),
                        )
                })
                .child(item("hm-pages", popup::Glyph::Calendar, ax::HM_PAGES).on_click(cx.listener(|v, _, _w, cx| {
                    v.home_menu = None;
                    v.edit.screen = Some(edit_view::Edit::Pages);
                    cx.notify();
                })))
                // motion: static (menu rows fixed while the menu is open; the menu animates as a whole)
                .when(!self.layout.home.feed, |d| {
                    d.child(item("hm-feed", popup::Glyph::Bell, ax::HM_FEED).on_click(cx.listener(|v, _, _w, cx| {
                        v.home_menu = None;
                        v.feed_set_enabled(true);
                        v.save_layout(cx);
                        cx.notify();
                    })))
                })
                .child(item("hm-widgets", popup::Glyph::Widgets, ax::HM_WIDGETS).on_click(cx.listener(|v, _, _w, cx| {
                    v.home_menu = None;
                    v.open_widget_picker(None, cx);
                    cx.notify();
                })))
                .child(item("hm-look", popup::Glyph::Sun, ax::HM_LOOK).on_click(cx.listener(|v, _, _w, cx| {
                    v.home_menu = None;
                    v.open_settings(Some(TSection::Look));
                    cx.notify();
                })))
                .child(item("hm-settings", popup::Glyph::Bolt, ax::HM_SETTINGS).on_click(cx.listener(|v, _, _w, cx| {
                    v.home_menu = None;
                    v.open_settings(None);
                    cx.notify();
                })))
                .into_any_element(),
        ]).collect()
    }

    /// Measure the wallpaper strip behind the top text (wordmark, date) when
    /// the wallpaper changed: copy it off the UI thread, average the top 30 %
    /// (centre 60 % of the width), hand it to `tang_ui::wall_text_pair`.
    fn wall_sample_refresh(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.wall_sample_dirty) {
            return;
        }
        let id = tang_android_bridge::theme::wallpaper_id(1);
        if id.is_some() && id == self.wall_sampled {
            return;
        }
        self.wall_sampled = id;
        let path = self.paths.cache.join("wall-sample.img");
        let task = cx.background_executor().spawn(async move {
            // Android hands out the wallpaper image only with storage access
            // Tang doesn't hold: fall back to the wallpaper's primary colour
            // (WallpaperColors, no permission), a whole-image estimate.
            let primary = || tang_android_bridge::theme::wallpaper_seeds().ok().and_then(|s| s[0]).map(|c| tang_theme::Rgb(c & 0xffffff));
            if !tang_android_bridge::theme::copy_system_wallpaper(&path.to_string_lossy()) {
                return primary();
            }
            let img = image::ImageReader::open(&path).ok()?.with_guessed_format().ok()?.decode().ok()?.thumbnail(256, 256).to_rgb8();
            let _ = std::fs::remove_file(&path);
            let (w, h) = img.dimensions();
            let (x0, x1, y1) = (w / 5, w - w / 5, (h * 3 / 10).max(1));
            let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
            for y in 0..y1 {
                for x in x0..x1.max(x0 + 1).min(w) {
                    let p = img.get_pixel(x, y);
                    r += p[0] as u64;
                    g += p[1] as u64;
                    b += p[2] as u64;
                    n += 1;
                }
            }
            // motion: static (a value, not a mount)
            (n > 0).then(|| tang_theme::Rgb((((r / n) as u32) << 16) | (((g / n) as u32) << 8) | (b / n) as u32))
        });
        cx.spawn(async move |this, cx| {
            let sample = task.await;
            let _ = this.update(cx, |_, cx| {
                log::info!("wallpaper top strip: {}", sample.map_or("unmeasured".to_string(), |c| format!("#{:06x}", c.0)));
                if !emboss_proto::paper() { tang_ui::set_wall_sample(sample); }
                cx.notify();
            });
        })
        .detach();
    }

    /// Open the unified settings screen, optionally deep-linked straight
    /// into one category's subpage (feature long-press menus, `>settings ‹page›`).
    pub(crate) fn open_settings(&mut self, section: Option<TSection>) {
        self.settings_open = true;
        self.settings_go(section);
        // A deep link opens straight on its subpage (no slide from the top
        // level); a plain open starts on the top level, also without motion.
        self.toggles.forget(&(70, 0));
        self.settings_query = text_input::single("", text_input::cap::SEARCH);
        self.settings_scroll.set_offset(gpui::Point::default());
    }

    /// Show a category's subpage (`None`: the top level). The page last
    /// shown stays drawn while it slides out.
    fn settings_go(&mut self, section: Option<TSection>) {
        if let Some(s) = section {
            self.settings_page_last = s;
            self.settings_sub_scroll.set_offset(gpui::Point::default());
        }
        self.settings_page = section;
        self.settings_flash = None;
        self.settings_kb_back = false;
    }

    /// Back inside settings: subpage → top level, then clear the search.
    /// `false` when there's nothing left to undo (Back closes settings).
    fn settings_back(&mut self) -> bool {
        if self.settings_page.is_some() {
            self.settings_go(None);
            return true;
        }
        // Android spends the first Back on the keyboard; the next one leaves
        // settings instead of only clearing the search.
        if !self.settings_query.text().is_empty() && !std::mem::take(&mut self.settings_kb_back) {
            self.settings_query = text_input::single("", text_input::cap::SEARCH);
            if self.focused == Some(FocusedField::SettingsSearch) {
                self.blur_field();
            }
            return true;
        }
        false
    }

    /// Values the top-level summaries are built from.
    fn settings_snapshot(&self, vw: f32) -> tang_core::tang_settings::Snapshot {
        let h = self.layout.home;
        tang_core::tang_settings::Snapshot {
            columns: lay::clamp_columns(self.layout.columns, vw),
            labels: h.labels,
            rotation: h.allow_rotation,
            dock_icons: self.layout.ws_dock(self.current_ws()).icons_per_row,
            dock_rows: self.layout.ws_dock(self.current_ws()).rows,
            haptics: h.haptics,
            swipe_drawer: h.swipe_drawer,
            swipe_down: h.swipe_down_notifications,
            drawer_labels: h.drawer_labels,
            rail: h.rail,
            search_first: self.config.search_on_home,
            theme: { let id = self.themes.active().name.clone(); self.bundles.list.iter().find(|b| b.id == id).map_or(id, |b| b.name.clone()) },
            icon_style: self.icon_style_str(),
            workspaces: self.layout.workspaces.len(),
            feed: h.feed,
            weather: self.layout.weather.enabled,
            default_home: actions::is_default_home(),
            hidden: self.config.search.hidden.len(),
        }
    }

    /// Search pill on the top level (scrolls with the large title).
    fn settings_search_bar(&self, t: &tang_theme::Theme, exposed: bool, cx: &mut Context<Self>) -> AnyElement {
        let empty = self.settings_query.text().is_empty();
        let editing = self.focused == Some(FocusedField::SettingsSearch);
        let ph = "Search settings";
        // Text field · Pill (muted, focus ring + halo, ✓ submits).
        let body: AnyElement = if editing {
            let style = tang_ui::text_field::TextFieldStyle::from_theme(t);
            div().w_full().child(self.text_field_el("settings-search-field", FocusedField::SettingsSearch, &style, ph, cx)).into_any_element()
        } else if empty {
            div().text_color(c(t.text_dim())).child(ph).into_any_element()
        } else {
            self.settings_query.text().to_string().into_any_element()
        };
        self.pill_field("settings-search", "settings-search-done", FocusedField::SettingsSearch, body, 1.0, self.settings_page.is_none(), cx)
            .relative()
            .children(exposed.then(|| self.a11y.mark("settings-search", tang_core::a11y::Role::EditText, if empty { ph.to_string() } else { self.settings_query.text().to_string() }, tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::EDITABLE | if editing { tang_core::a11y::flag::FOCUSED } else { 0 })).flatten())
            .mx(px(16.0))
            .mt(px(4.0))
            .mb(px(8.0))
            .ty(Type::P)
            .on_click(cx.listener(|v, _, _w, cx| {
                // A page is open over the top level: its taps (e.g. the
                // Dark mode switch) must not reach this pill underneath.
                if v.settings_page.is_some() {
                    return;
                }
                v.focus_field(FocusedField::SettingsSearch);
                cx.notify();
            }))
            .into_any_element()
    }

    /// Category glyph: the theme accent on a muted disc.
    fn settings_glyph(s: TSection) -> popup::Glyph {
        match s {
            TSection::Home => popup::Glyph::Widgets,
            TSection::Dock => popup::Glyph::Pin,
            TSection::Gestures => popup::Glyph::Bolt,
            TSection::Drawer => popup::Glyph::Keyboard,
            TSection::Look => popup::Glyph::Sun,
            TSection::Workspaces => popup::Glyph::Open,
            TSection::Lowdown => popup::Glyph::Calendar,
            TSection::System => popup::Glyph::Shield,
            TSection::Hidden => popup::Glyph::Hide,
        }
    }

    /// Material switch whose knob slides and track crossfades (level from `tog`).
    fn settings_switch(&self, t: &tang_theme::Theme, id: &str, on: bool) -> gpui::Div {
        use tang_ui::menu::{KNOB, SWITCH_H, SWITCH_W};
        let l = self.tog(73, tkey(id), on).clamp(0.0, 1.0);
        if tang_ui::skin::on() {
            return tang_ui::menu::switch_at(t, l);
        }
        let inset = (SWITCH_H - KNOB) / 2.0;
        let knob_c = tang_ui::enter::fade(c(t.surface()), l);
        div()
            .relative()
            .flex_none()
            .w(px(SWITCH_W))
            .h(px(SWITCH_H))
            .rounded(px(SWITCH_H))
            .bg(c(popup::muted(t)))
            .child(div().absolute().inset_0().rounded(px(SWITCH_H)).bg(tang_ui::enter::fade(c(t.accent()), l)))
            .child(div().absolute().top(px(inset)).left(px(inset + l * (SWITCH_W - KNOB - 2.0 * inset))).size(px(KNOB)).rounded(px(KNOB)).bg(c(t.text_dim())).child(div().size_full().rounded(px(KNOB)).bg(knob_c)))
    }

    /// Accent wash on the row a search jumped to, fading over 1.5 s.
    fn settings_flash_lv(&self, id: &str) -> f32 {
        let Some((fid, at)) = self.settings_flash else { return 0.0 };
        if fid != id {
            return 0.0;
        }
        let k = if tang_ui::pill::reduce_motion() { 0.0 } else { 1.0 - at.elapsed().as_secs_f32() / 1.5 };
        if k > 0.0 {
            self.icons_moving.set(true);
        }
        k.clamp(0.0, 1.0)
    }

    /// Two-line Material list item: title, description, trailing control.
    /// Titles and descriptions wrap (font scale 2.0 never clips).
    fn settings_row(&self, t: &tang_theme::Theme, id: &'static str, desc: String, trail: SetTrail, exposed: bool) -> gpui::Stateful<gpui::Div> {
        use tang_core::a11y::{flag, Role};
        let title = tang_core::tang_settings::row(id).map_or(id, |r| r.title);
        let (role, flags, ax) = match &trail {
            SetTrail::Switch(on) => (Role::Toggle, flag::CLICKABLE | flag::CHECKABLE | if *on { flag::CHECKED } else { 0 }, format!("{title}, {desc}")),
            SetTrail::Value(v) => (Role::Button, flag::CLICKABLE, format!("{title}, {v}, {desc}")),
            SetTrail::Chevron => (Role::Button, flag::CLICKABLE, format!("{title}, {desc}")),
        };
        let flash = self.settings_flash_lv(id);
        let trailing = match trail {
            SetTrail::Switch(on) => self.settings_switch(t, id, on).into_any_element(),
            SetTrail::Value(v) => div().flex_none().max_w(px(136.0)).ty(Type::P).text_color(c(t.text_dim())).child(v).into_any_element(),
            SetTrail::Chevron => div().flex_none().ty(Type::H3).text_color(c(t.text_dim())).child("›").into_any_element(),
        };
        div()
            .id(id)
            .relative()
            .children(exposed.then(|| self.a11y.mark(id, role, ax, flags)).flatten())
            .flex_none()
            .min_h(px(64.0))
            .px_4()
            .py_2()
            .flex()
            .items_center()
            .gap_4()
            .rounded(px(if tang_ui::skin::on() { 24.0 } else { 0.0 }))
            .bg(tang_ui::enter::fade(c(t.accent()), 0.28 * flash))
            .active(|d| if tang_ui::skin::on() { d.opacity(0.7) } else { d.bg(c(popup::muted(t))) })
            .child(
                div().flex_1().min_w_0().flex().flex_col()
                    .child(div().ty(Type::P).text_color(c(t.text())).child(title))
                    .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(desc)),
            )
            .child(trailing)
    }

    /// Small accent subheader inside a subpage.
    fn settings_subheader(&self, t: &tang_theme::Theme, text: &'static str) -> AnyElement {
        div().flex_none().px_4().pt_4().pb_1().ty(Type::Label).text_color(c(t.accent())).child(Type::Label.text(text)).into_any_element()
    }

    /// Settings, laid out like Android's Settings app (docs/design/settings.md):
    /// a top level of categories with live summaries, one subpage per
    /// category (shared-axis X between them), and one search over everything.
    fn settings_view(&self, vw: f32, top: f32, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        use tang_core::a11y::{flag, Role};
        use tang_core::tang_settings as ts;
        let t = self.themes.active().clone();
        // Shared axis X: 0 = top level, 1 = subpage.
        let page_lv = self.tog(70, 0, self.settings_page.is_some());
        let pc = page_lv.clamp(0.0, 1.0);
        let sub_exposed = pc > 0.5;
        let top_exposed = !sub_exposed;
        let shift = 0.3 * vw;
        // How far the whole screen is in (its raised pieces grow with it).
        let page_a = self.fx.settings.look(&self.fx.a, self.fx.ds()).alpha.clamp(0.0, 1.0);
        let page = self.settings_page.unwrap_or(self.settings_page_last);

        // ── Top level ──
        let snap = self.settings_snapshot(vw);
        let query = self.settings_query.text().to_string();
        let hits = ts::search(&query);
        let searching = hits.is_some();
        // Large title collapses into the app bar as the list scrolls.
        let k = (-f32::from(self.settings_scroll.offset().y) / 56.0).clamp(0.0, 1.0);
        let mut list = div()
            .id("settings-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .child(
                div().flex_none().px_4().pt_2().pb_3().opacity(1.0 - k).ty(Type::H1).text_color(c(t.text()))
                    .children(top_exposed.then(|| self.a11y.mark("settings-title", Role::View, tang_core::a11y::HM_SETTINGS, flag::HEADING)).flatten())
                    .child(tang_core::a11y::HM_SETTINGS),
            )
            .child(self.settings_search_bar(&t, top_exposed, cx));
        // Categories fold away while searching; results fold in.
        let cat_lv = self.tog(71, 0, !searching).clamp(0.0, 1.0);
        let mut cats = div().flex_none().flex().flex_col().max_h(px(9.0 * 160.0 * cat_lv)).overflow_hidden().opacity(cat_lv);
        for s in TSection::ALL {
            let sum = ts::summary(s, &snap);
            let sid = format!("settings-cat/{}", s.slug());
            cats = cats.child(
                div()
                    .id(gpui::SharedString::from(sid.clone()))
                    .relative()
                    .children((top_exposed && !searching).then(|| self.a11y.mark(sid.clone(), Role::Button, format!("{}, {sum}", s.header()), flag::CLICKABLE)).flatten())
                    .min_h(px(72.0))
                    .px_4()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_4()
                    .active(|d| if tang_ui::skin::on() { d.opacity(0.7) } else { d.bg(c(popup::muted(&t))) })
                    .child(div().flex_none().relative().size(px(40.0)).rounded(px(20.0)).map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(20.0, tang_ui::skin::Kind::Raised)) } else { d.bg(c(popup::muted(&t))) }).flex().items_center().justify_center().child(glyph_px(22.0, Self::settings_glyph(s), c(t.accent()))))
                    .child(
                        div().flex_1().min_w_0().flex().flex_col()
                            .child(div().ty(Type::P).text_color(c(t.text())).child(s.header()))
                            .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(sum)),
                    )
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        // A subpage covers the top level: a tap meant for
                        // it (Look & theme › Icon shape) must not also
                        // open the category underneath.
                        if v.settings_page.is_some() {
                            return;
                        }
                        v.settings_go(Some(s));
                        cx.notify();
                    })),
            );
        }
        list = list.child(cats);
        // Search results: ranked hits, then the rest folding shut.
        let hit_ids: Vec<&'static str> = hits.as_ref().map(|h| h.iter().map(|r| r.id).collect()).unwrap_or_default();
        let none_lv = self.tog(67, 0, searching && hit_ids.is_empty()).clamp(0.0, 1.0);
        list = list.child(div().flex_none().max_h(px(64.0 * none_lv)).overflow_hidden().opacity(none_lv).px_4().py(px(12.0 * none_lv)).ty(Type::P).text_color(c(t.text_dim())).child("No settings match"));
        let order = hit_ids.iter().copied().chain(ts::ROWS.iter().map(|r| r.id).filter(|id| !hit_ids.contains(id)));
        for id in order {
            let Some(r) = ts::row(id) else { continue };
            let shown = hit_ids.contains(&id);
            let lv = self.tog(64, tkey(id), shown).clamp(0.0, 1.0);
            if lv <= 0.0 {
                continue;
            }
            let rid = format!("settings-hit/{id}");
            list = list.child(
                div()
                    .id(gpui::SharedString::from(rid.clone()))
                    .relative()
                    .children((top_exposed && shown).then(|| self.a11y.mark(rid.clone(), Role::Button, format!("{}, {}", r.title, ts::breadcrumb(r)), flag::CLICKABLE)).flatten())
                    .flex_none()
                    .min_h(px(64.0 * lv))
                    .max_h(px(160.0 * lv))
                    .overflow_hidden()
                    .opacity(lv)
                    .px_4()
                    .py(px(8.0 * lv))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .active(|d| d.bg(c(popup::muted(&t))))
                    .child(div().ty(Type::P).text_color(c(t.text())).child(r.title))
                    .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(ts::breadcrumb(r)))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        if v.settings_page.is_some() {
                            return;
                        }
                        if v.focused == Some(FocusedField::SettingsSearch) {
                            v.blur_field();
                        }
                        v.settings_go(Some(r.section));
                        v.settings_flash = Some((r.id, Instant::now()));
                        v.settings_flash_scrolled.set(false);
                        cx.notify();
                    })),
            );
        }
        list = list.child(div().h(px(24.0 + bottom)).flex_none());
        let top_bar = div().min_h(px(48.0)).px_2().flex().items_center().gap_2().flex_none().map(|d| if tang_ui::skin::on() { d.px_4().pt(px(8.0)).pb(px(8.0)).gap_4() } else { d })
            .child(
                div().id("settings-back").flex_none().relative().children(top_exposed.then(|| self.a11y.mark("settings-back", Role::Button, tang_core::a11y::FEED_READER_BACK.replace("feed", "home"), flag::CLICKABLE)).flatten()).size(px(48.0)).flex().items_center().justify_center().children(tang_ui::skin::on().then(|| tang_ui::skin::piece(24.0, tang_ui::skin::Kind::Raised))).active(|d| d.opacity(0.7)).child(tang_ui::rec_glyph(tang_ui::RecGlyph::Back, c(t.text()), 24.0))
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.settings_open = false;
                        if v.focused == Some(FocusedField::SettingsSearch) { v.blur_field(); }
                        cx.notify();
                    })),
            )
            .child(div().flex_1().min_w_0().opacity(k).ty(Type::H2).text_color(c(t.text())).child(tang_core::a11y::HM_SETTINGS));
        let top_level = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(vw))
            .left(px(-shift * pc))
            .opacity(1.0 - pc)
            .flex()
            .flex_col()
            .child(tang_ui::skin::level(page_a * (1.0 - pc)))
            .child(top_bar)
            .child(if tang_ui::skin::on() && pc < 0.5 { feed_view::list_edges(list.into_any_element(), 0.0) } else { list.into_any_element() });

        // ── Subpage ── (drawn while in or leaving)
        let sub = (page_lv > 0.001).then(|| self.settings_subpage(&t, page, vw, bottom, sub_exposed, cx)).map(|body| {
            div().absolute().top_0().bottom_0().w(px(vw)).left(px(shift * (1.0 - pc))).opacity(pc).when(!tang_ui::skin::on(), |d| d.bg(c(t.surface()))).flex().flex_col().child(tang_ui::skin::level(page_a * pc)).child(body)
        });

        div()
            .id("settings")
            .absolute()
            .inset_0()
            .occlude()
            // TalkBack: home behind the settings screen is out of reach.
            .children(self.a11y.mark(format!("{}settings", crate::a11y::COVER), Role::Pane, tang_core::a11y::HM_SETTINGS, flag::DISMISSABLE))
            .map(|d| if tang_ui::skin::on() { d.child(self.own_sheet()) } else { d.bg(c(t.surface())) })
            .pt(px(top))
            .flex()
            .flex_col()
            .child(div().relative().flex_1().min_h_0().overflow_hidden().child(top_level).children(sub))
            .children(self.web_consent_view(cx))
            .into_any_element()
    }

    /// One category's subpage: app bar (← + title) and its rows.
    fn settings_subpage(&self, t: &tang_theme::Theme, page: TSection, vw: f32, bottom: f32, ex: bool, cx: &mut Context<Self>) -> AnyElement {
        use tang_core::a11y::{flag, Role};
        let prefs = self.layout.home;
        let on_off = |b: bool| if b { "On" } else { "Off" };
        let desc = |id: &str| tang_core::tang_settings::row(id).map_or(String::new(), |r| r.desc.to_string());
        let mut kids: Vec<(Option<&'static str>, AnyElement)> = vec![];
        match page {
            TSection::Home => {
                kids.push((None, self.mini_home(vw)));
                let cols = lay::clamp_columns(self.layout.columns, vw);
                kids.push((Some("set-cols"), div().id("set-cols").flex_none().bg(tang_ui::enter::fade(c(t.accent()), 0.28 * self.settings_flash_lv("set-cols"))).child(self.slider(SliderKey::Cols, lay::MIN_COLUMNS, lay::fit_columns(vw), cols, "Grid columns", "Home screen · labels hide under 40 dp cells", cx)).into_any_element()));
                kids.push((Some("set-labels"), self.settings_row(t, "set-labels", desc("set-labels"), SetTrail::Switch(prefs.labels), ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.layout.home.labels = !v.layout.home.labels;
                    v.save_layout(cx);
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-newapps"), self.settings_row(t, "set-newapps", desc("set-newapps"), SetTrail::Switch(prefs.add_new_apps), ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.layout.home.add_new_apps = !v.layout.home.add_new_apps;
                    v.save_layout(cx);
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-clock24"), self.settings_row(t, "set-clock24", desc("set-clock24"), SetTrail::Switch(self.config.clock_24h), ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.config.clock_24h = !v.config.clock_24h;
                    tang_core::clock::set_24h(v.config.clock_24h);
                    if let Err(e) = v.config.save(&v.paths.config) {
                        log::error!("config.toml: {e}");
                    }
                    v.config_mtime = persist::mtime(&v.paths.config);
                    // Every shown time is formatted at compose: recompose now.
                    v.refresh_lowdown();
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-rotate"), self.settings_row(t, "set-rotate", desc("set-rotate"), SetTrail::Switch(prefs.allow_rotation), ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.layout.home.allow_rotation = !v.layout.home.allow_rotation;
                    actions::set_allow_rotation(v.layout.home.allow_rotation);
                    v.save_layout(cx);
                    cx.notify();
                })).into_any_element()));
            }
            TSection::Dock => {
                let dock = self.layout.ws_dock(self.current_ws()).clone();
                kids.push((None, self.mini_home(vw)));
                kids.push((Some("set-dock-icons"), div().id("set-dock-icons").flex_none().bg(tang_ui::enter::fade(c(t.accent()), 0.28 * self.settings_flash_lv("set-dock-icons"))).child(self.slider(SliderKey::DockIcons, lay::MIN_DOCK_ICONS, lay::fit_dock_icons(vw), dock.icons_per_row, "Icons per row", "Lowering moves the rightmost dock apps to home", cx)).into_any_element()));
                kids.push((Some("set-dock-rows"), div().id("set-dock-rows").flex_none().min_h(px(64.0)).px_4().flex().items_center().gap_3()
                    .bg(tang_ui::enter::fade(c(t.accent()), 0.28 * self.settings_flash_lv("set-dock-rows")))
                    .child(div().flex_1().min_w_0().flex().flex_col()
                        .child(div().ty(Type::P).text_color(c(t.text())).child("Rows"))
                        .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(desc("set-dock-rows"))))
                    .child(div().flex().flex_none().map(|d| if tang_ui::skin::on() { d.relative().rounded(px(24.0)).child(tang_ui::skin::piece(24.0, tang_ui::skin::Kind::Well)) } else { d.rounded(px(12.0)).border_2().border_color(c(t.text())).overflow_hidden() }).children(
                        (1u32..=3).map(|n| {
                            let on = dock.rows == n;
                            // GPUI doesn't clip children to the border's radius:
                            // round the end segments to its 10 dp inner corner.
                            div().id(("dock-rows", n as usize)).relative().children(ex.then(|| self.a11y.mark(format!("dock-rows/{n}"), Role::Button, format!("Dock rows {n}"), flag::CLICKABLE | if on { flag::SELECTED } else { 0 })).flatten()).w(px(48.0)).h(px(48.0)).flex().items_center().justify_center()
                                .when(n == 1, |d| d.rounded_l(px(10.0)))
                                .when(n == 3, |d| d.rounded_r(px(10.0)))
                                .map(|d| { let lv = self.tog(60, n as u64, on).clamp(0.0, 1.0); if tang_ui::skin::on() { d.when(on, |d| d.child(div().absolute().inset(px(4.0 + 12.0 * (1.0 - lv))).child(tang_ui::skin::piece(20.0, tang_ui::skin::Kind::Pill)))) } else { d.bg(tang_ui::enter::fade(c(t.accent()), lv)) } })
                                // A3: the selected segment crossfades (P5/P10); text flips at half-way.
                                .text_color(c(match (self.tog(60, n as u64, on) > 0.5, tang_ui::skin::on()) { (true, true) => t.accent(), (true, false) => t.bg(), _ => t.text() }))
                                .child(n.to_string())
                                .on_click(cx.listener(move |v, _, _w, cx| {
                                    let d = v.layout.ws_dock(v.current_ws()).clone();
                                    if d.rows != n {
                                        v.set_dock(d.icons_per_row, n, cx);
                                    }
                                    cx.notify();
                                }))
                                .into_any_element()
                        }).collect::<Vec<_>>(),
                    )).into_any_element()));
            }
            TSection::Gestures => {
                kids.push((Some("set-haptics"), self.settings_row(t, "set-haptics", desc("set-haptics"), SetTrail::Switch(prefs.haptics), ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.layout.home.haptics = !v.layout.home.haptics;
                    v.save_layout(cx);
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-swipe"), self.settings_row(t, "set-swipe", desc("set-swipe"), SetTrail::Switch(prefs.swipe_drawer), ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.layout.home.swipe_drawer = !v.layout.home.swipe_drawer;
                    v.save_layout(cx);
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-notif"), self.settings_row(t, "set-notif", desc("set-notif"), SetTrail::Switch(prefs.swipe_down_notifications), ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.layout.home.swipe_down_notifications = !v.layout.home.swipe_down_notifications;
                    v.save_layout(cx);
                    cx.notify();
                })).into_any_element()));
                let access = actions::notification_access();
                let dots_desc = if access { "On · uses notification access".to_string() } else { "Needs notification access · tap to allow".to_string() };
                kids.push((Some("set-dots"), self.settings_row(t, "set-dots", dots_desc, SetTrail::Switch(access), ex).on_click(cx.listener(|_v, _, _w, cx| {
                    actions::open_notification_access();
                    cx.notify();
                })).into_any_element()));
            }
            TSection::Drawer => {
                kids.push((None, self.settings_subheader(t, "APP DRAWER")));
                let dcols = lay::clamp_columns(self.layout.drawer_cols(), vw);
                kids.push((Some("set-drawer-cols"), div().id("set-drawer-cols").flex_none().bg(tang_ui::enter::fade(c(t.accent()), 0.28 * self.settings_flash_lv("set-drawer-cols"))).child(self.slider(SliderKey::DrawerCols, lay::MIN_COLUMNS, lay::fit_columns(vw), dcols, "Drawer columns", "Apps per row in the drawer · labels hide under 40 dp cells", cx)).into_any_element()));
                kids.push((Some("set-drawer-labels"), self.settings_row(t, "set-drawer-labels", desc("set-drawer-labels"), SetTrail::Switch(prefs.drawer_labels), ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.layout.home.drawer_labels = !v.layout.home.drawer_labels;
                    v.save_layout(cx);
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-rail"), self.settings_row(t, "set-rail", desc("set-rail"), SetTrail::Switch(prefs.rail), ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.layout.home.rail = !v.layout.home.rail;
                    v.save_layout(cx);
                    cx.notify();
                })).into_any_element()));
                kids.push((None, self.settings_subheader(t, "COMMAND BAR")));
                kids.push((Some("set-contacts"), self.settings_row(t, "set-contacts", desc("set-contacts"), SetTrail::Switch(self.config.search.contacts), ex).on_click(cx.listener(|v, _, _w, cx| {
                    let on = !v.config.search.contacts;
                    v.set_contacts_search(on);
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-web"), self.settings_row(t, "set-web", desc("set-web"), SetTrail::Switch(self.config.search.web_suggestions), ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.web_suggest_toggle();
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-searchfirst"), self.settings_row(t, "set-searchfirst", desc("set-searchfirst"), SetTrail::Switch(self.config.search_on_home), ex).on_click(cx.listener(|v, _, _w, cx| {
                    // HOME / resume open the keyboard with the Frequent row; dock hides.
                    v.config.search_on_home = !v.config.search_on_home;
                    if let Err(e) = v.config.save(&v.paths.config) {
                        log::error!("config.toml: {e}");
                    }
                    v.config_mtime = persist::mtime(&v.paths.config);
                    cx.notify();
                })).into_any_element()));
            }
            TSection::Look => {
                let id = self.themes.active().name.clone();
                let theme_name = self.bundles.list.iter().find(|b| b.id == id).map_or(id, |b| b.name.clone());
                kids.push((Some("set-theme"), self.settings_row(t, "set-theme", theme_name, SetTrail::Chevron, ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.settings_open = false;
                    v.edit.picker = Some(None);
                    cx.notify();
                })).into_any_element()));
                let style = match self.icon_style_str().as_str() {
                    "original" => "Original",
                    "tinted" => "Tinted",
                    _ => "Icon pack",
                };
                let dark = self.look_is_dark(None);
                kids.push((Some("set-dark"), self.settings_row(t, "set-dark", desc("set-dark"), SetTrail::Switch(dark), ex).on_click(cx.listener(move |v, _, _w, cx| {
                    v.set_look_dark(None, !dark);
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-icons"), self.settings_row(t, "set-icons", style.to_string(), SetTrail::Chevron, ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.settings_open = false;
                    v.open_icon_picker(cx);
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-wallpaper"), self.settings_row(t, "set-wallpaper", desc("set-wallpaper"), SetTrail::Chevron, ex).on_click(cx.listener(|_v, _, _w, cx| {
                    actions::open_wallpaper();
                    cx.notify();
                })).into_any_element()));
                // v2 paper look only: photo or a solid colour behind home.
                if let Some(bgi) = emboss_proto::background() {
                    kids.push((Some("set-background"), self.settings_row(t, "set-background", desc("set-background"), SetTrail::Value(emboss_proto::BACKGROUNDS[bgi].0.to_string()), ex).on_click(cx.listener(move |_v, _, _w, cx| {
                        emboss_proto::set_background(bgi + 1);
                        cx.notify();
                    })).into_any_element()));
                }
                let shape = tang_theme::bundle::IconShape::from_index(prefs.icon_shape).name();
                kids.push((Some("set-shape"), self.settings_row(t, "set-shape", shape.to_string(), SetTrail::Chevron, ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.shape_picker = true;
                    cx.notify();
                })).into_any_element()));
            }
            TSection::Workspaces => {
                kids.push((Some("set-workspaces"), self.settings_row(t, "set-workspaces", desc("set-workspaces"), SetTrail::Chevron, ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.settings_open = false;
                    v.edit.screen = Some(edit_view::Edit::Workspaces);
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-feed"), self.settings_row(t, "set-feed", desc("set-feed"), SetTrail::Switch(prefs.feed), ex).on_click(cx.listener(|v, _, _w, cx| {
                    let on = !v.layout.home.feed;
                    v.feed_set_enabled(on);
                    v.save_layout(cx);
                    cx.notify();
                })).into_any_element()));
            }
            TSection::Lowdown => {
                let lp = self.layout.lowdown.clone();
                // Each switch/value saves the layout and re-ranks the Lowdown at once.
                macro_rules! lrow {
                    ($id:literal, $trail:expr, $f:expr) => {
                        kids.push((Some($id), self.settings_row(t, $id, desc($id), $trail, ex).on_click(cx.listener(|v, _, _w, cx| {
                            let f: fn(&mut tang_core::lowdown::LowdownPrefs) = $f;
                            f(&mut v.layout.lowdown);
                            v.save_layout(cx);
                            v.refresh_lowdown();
                            cx.notify();
                        })).into_any_element()));
                    };
                }
                lrow!("set-day", SetTrail::Switch(lp.day), |p| p.day = !p.day);
                lrow!("set-morning", SetTrail::Switch(lp.morning), |p| p.morning = !p.morning);
                let eve = if lp.evening_hour == 0 { "Off".to_owned() } else { format!("{}:00", lp.evening_hour) };
                lrow!("set-evening", SetTrail::Value(eve), |p| {
                    let h = tang_core::lowdown::EVENING_HOURS;
                    p.evening_hour = h[(h.iter().position(|x| *x == p.evening_hour).unwrap_or(0) + 1) % h.len()];
                });
                lrow!("set-leave", SetTrail::Value(format!("{} min", lp.leave_buffer_min)), |p| {
                    let b = tang_core::lowdown::LEAVE_BUFFERS;
                    p.leave_buffer_min = b[(b.iter().position(|x| *x == p.leave_buffer_min).unwrap_or(0) + 1) % b.len()];
                });
                let smart_ready = self.feed_smart_on();
                kids.push((Some("set-smartpicks"), self.settings_row(t, "set-smartpicks", desc("set-smartpicks"), if smart_ready { SetTrail::Switch(lp.smart) } else { SetTrail::Chevron }, ex).on_click(cx.listener(move |v, _, _w, cx| {
                    if smart_ready {
                        v.layout.lowdown.smart = !v.layout.lowdown.smart;
                        v.save_layout(cx);
                        v.refresh_lowdown();
                    } else {
                        // Smart topics are off: jump to their sheet.
                        v.settings_open = false;
                        v.feed_smart_open(cx);
                    }
                    cx.notify();
                })).into_any_element()));
                lrow!("set-notes", SetTrail::Switch(lp.descriptions), |p| p.descriptions = !p.descriptions);
                let access = actions::notification_access();
                kids.push((Some("set-notiftext"), self.settings_row(t, "set-notiftext", desc("set-notiftext"), SetTrail::Switch(lp.notifications && access), ex).on_click(cx.listener(move |v, _, _w, cx| {
                    if !access {
                        // Needs the listener first; the switch turns on with it.
                        v.layout.lowdown.notifications = true;
                        actions::open_notification_access();
                    } else {
                        v.layout.lowdown.notifications = !v.layout.lowdown.notifications;
                    }
                    v.save_layout(cx);
                    v.refresh_lowdown();
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-reminders"), self.settings_row(t, "set-reminders", desc("set-reminders"), SetTrail::Switch(lp.screen_off), ex).on_click(cx.listener(|v, _, _w, cx| {
                    let on = !v.layout.lowdown.screen_off;
                    v.layout.lowdown.screen_off = on;
                    // POST_NOTIFICATIONS is asked only here, when reminders go on.
                    if on { tang_android_bridge::lowdown::ask_notify(); }
                    v.save_layout(cx);
                    v.refresh_lowdown();
                    cx.notify();
                })).into_any_element()));
                let has_feed = self.pager_state().0.iter().any(|(_, k)| *k == tang_core::pager::PageKind::Feed);
                let custom = actions::files_dir().join(tang_core::lowdown_script::SCRIPT_FILE).exists();
                kids.push((Some("set-script"), self.settings_row(t, "set-script", desc("set-script"), if has_feed { SetTrail::Value(if custom { "Yours".into() } else { "Default".into() }) } else { SetTrail::Value("Needs a Feed page".into()) }, ex).on_click(cx.listener(|v, _, _w, cx| {
                    if v.feed_open_lowdown_script() {
                        v.settings_open = false;
                    }
                    cx.notify();
                })).into_any_element()));
                let n = self.lowdown_facts.as_ref().map_or(0, |f| lowdown_mutes_today(&actions::files_dir(), f.now.secs).len());
                kids.push((Some("set-forget"), self.settings_row(t, "set-forget", desc("set-forget"), SetTrail::Value(if n == 0 { "None".into() } else { format!("{n} hidden") }), ex).on_click(cx.listener(|v, _, _w, cx| {
                    let _ = std::fs::remove_file(actions::files_dir().join(LOWDOWN_MUTES));
                    v.refresh_lowdown();
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-lowdown"), self.settings_row(t, "set-lowdown", desc("set-lowdown"), SetTrail::Chevron, ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.settings_open = false;
                    v.open_calendars(cx);
                    cx.notify();
                })).into_any_element()));
                let wdesc = format!("{} · {}", on_off(self.layout.weather.enabled), desc("set-weather"));
                kids.push((Some("set-weather"), self.settings_row(t, "set-weather", wdesc, SetTrail::Chevron, ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.settings_open = false;
                    v.open_weather_sheet();
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-privacy"), div().id("set-privacy").flex_none().px_4().py_3().flex().flex_col().gap_1()
                    .children(ex.then(|| self.a11y.mark("set-privacy", tang_core::a11y::Role::View, "Your day stays on this phone", 0)).flatten())
                    .child(div().ty(Type::H4).text_color(c(t.text())).child("Your day stays on this phone"))
                    .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(desc("set-privacy")))
                    .into_any_element()));
            }
            TSection::System => {
                let default_home = actions::is_default_home();
                kids.push((Some("set-default"), self.settings_row(t, "set-default", desc("set-default"), SetTrail::Value(if default_home { "✓ Default".into() } else { "Set…".into() }), ex).on_click(cx.listener(|_v, _, _w, cx| {
                    actions::request_default_home();
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-export"), self.settings_row(t, "set-export", desc("set-export"), SetTrail::Chevron, ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.config_export();
                    cx.notify();
                })).into_any_element()));
                kids.push((Some("set-import"), self.settings_row(t, "set-import", desc("set-import"), SetTrail::Chevron, ex).on_click(cx.listener(|v, _, _w, cx| {
                    v.config_import_pick();
                    cx.notify();
                })).into_any_element()));
            }
            TSection::Hidden => {
                kids.push((Some("set-hidden"), div().id("set-hidden").flex_none().px_4().py_2().bg(tang_ui::enter::fade(c(t.accent()), 0.28 * self.settings_flash_lv("set-hidden"))).ty(Type::Details).text_color(c(t.text_dim())).child(desc("set-hidden")).into_any_element()));
                for e in self.settings_hidden_rows(t, ex, cx) {
                    kids.push((None, e));
                }
            }
        }
        // Search jump: scroll the flashed row into view once.
        if let Some((fid, _)) = self.settings_flash {
            if !self.settings_flash_scrolled.get() {
                if let Some(ix) = kids.iter().position(|(id, _)| *id == Some(fid)) {
                    self.settings_sub_scroll.scroll_to_item(ix);
                }
                self.settings_flash_scrolled.set(true);
            }
        }
        let list = div()
            .id(("settings-sub", page as usize))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.settings_sub_scroll)
            .children({
                // v2: runs of rows share a raised card; headings and the preview sit between.
                let v2 = tang_ui::skin::on();
                let row: Vec<bool> = kids.iter().map(|(id, _)| id.is_some() || page == TSection::Hidden).collect();
                kids.into_iter().enumerate().map(move |(i, (_, e))| {
                    if !v2 || !row[i] {
                        return e;
                    }
                    let (first, last) = (i == 0 || !row[i - 1], i + 1 == row.len() || !row[i + 1]);
                    div().relative().flex_none().mx(px(16.0)).when(first, |d| d.mt(px(8.0)).pt(px(8.0))).when(last, |d| d.mb(px(8.0)).pb(px(8.0)))
                        .child(tang_ui::skin::group(first, last, 24.0)).child(e).into_any_element()
                }).collect::<Vec<_>>()
            })
            .child(div().h(px(24.0 + bottom)).flex_none());
        let list = if tang_ui::skin::on() && ex { feed_view::list_edges(list.into_any_element(), 0.0) } else { list.into_any_element() };
        let bar = div().min_h(px(48.0)).py_1().px_2().flex().items_center().gap_2().flex_none().map(|d| if tang_ui::skin::on() { d.px_4().pt(px(8.0)).pb(px(8.0)).gap_4() } else { d })
            .child(
                div().id("settings-sub-back").flex_none().relative().children(ex.then(|| self.a11y.mark("settings-sub-back", Role::Button, "Back to settings", flag::CLICKABLE)).flatten()).size(px(48.0)).flex().items_center().justify_center().children(tang_ui::skin::on().then(|| tang_ui::skin::piece(24.0, tang_ui::skin::Kind::Raised))).active(|d| d.opacity(0.7)).child(tang_ui::rec_glyph(tang_ui::RecGlyph::Back, c(t.text()), 24.0))
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.settings_go(None);
                        cx.notify();
                    })),
            )
            .child(div().flex_1().min_w_0().relative().ty(Type::H2).text_color(c(t.text())).children(ex.then(|| self.a11y.mark("settings-sub-title", Role::View, page.header(), flag::HEADING)).flatten()).child(page.header()));
        div().size_full().flex().flex_col().child(bar).child(list).into_any_element()
    }

    /// Hidden apps subpage rows: the list with Unhide, or one empty line.
    fn settings_hidden_rows(&self, t: &tang_theme::Theme, ex: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hidden = self.config.search.hidden.clone();
        let label_of = |h: &str| {
            self.apps.iter().find(|a| a.id.0 == h || a.id.package() == h).map(|a| a.label.clone()).unwrap_or_else(|| h.to_string())
        };
        let mut out = vec![];
        // A2: the empty line and the hidden rows come and go (P4 / P9).
        let empty_lv = self.tog(62, 0, hidden.is_empty()).clamp(0.0, 1.0);
        if empty_lv > 0.0 {
            out.push(div().flex_none().max_h(px(96.0 * empty_lv)).overflow_hidden().opacity(empty_lv).px_4().py_3().ty(Type::P).text_color(c(t.text_dim())).child("No hidden apps. To hide one, long-press it and tap Hide.").into_any_element());
        }
        let hkeys: Vec<u64> = hidden.iter().map(tkey).collect();
        let (hrows, hmoving) = self.hidden_flip.frame(&hkeys, Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
        if hmoving {
            self.icons_moving.set(true);
        }
        for (d, (hk, _)) in hrows.iter().enumerate() {
            self.hidden_flip.record(hk, [0.0, d as f32 * 56.0, 0.0, 56.0]);
        }
        for (hk, fx) in hrows.iter() {
            let Some(n) = hkeys.iter().position(|k| k == hk).filter(|_| !fx.leaving) else {
                out.push(div().flex_none().h(px(56.0 * fx.grow)).into_any_element());
                continue;
            };
            let h = &hidden[n];
            let fx = *fx;
            let entry = h.clone();
            let name = label_of(h);
            out.push(
                div().id(("hidden", n)).flex_none().min_h(px(56.0 * fx.grow)).max_h(px(160.0 * fx.grow)).overflow_hidden().relative().left(px(fx.dx)).top(px(fx.dy)).opacity(fx.alpha).px_4().flex().items_center().gap_3()
                    .child(div().flex_1().min_w_0().ty(Type::P).text_color(c(t.text())).child(name.clone()))
                    .child(
                        div().id(("unhide", n)).relative().children(ex.then(|| self.a11y.mark(format!("unhide/{n}"), tang_core::a11y::Role::Button, format!("Unhide {name}"), tang_core::a11y::flag::CLICKABLE)).flatten()).flex_none().min_h(px(48.0)).px_4().flex().items_center().map(|d| if tang_ui::skin::on() { tang_ui::pill_key(d, 24.0, t.text(), t.bg()) } else { d.rounded(px(24.0)).bg(c(popup::muted(t))).text_color(c(t.text())) }).child("Unhide")
                            .on_click(cx.listener(move |v, _, _w, cx| {
                                v.unhide(&entry);
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    /// Live mini home (grid + dock rows), following a slider while it moves.
    fn mini_home(&self, vw: f32) -> AnyElement {
        let t = self.themes.active();
        let cols = match self.slider_pending {
            Some((SliderKey::Cols, v)) => v,
            _ => lay::clamp_columns(self.layout.columns, vw),
        };
        let icons = match self.slider_pending {
            Some((SliderKey::DockIcons, v)) => v,
            _ => self.layout.ws_dock(self.current_ws()).icons_per_row,
        };
        let rows = self.home_dims.1.max(1);
        let ws = self.current_ws();
        let n = self.layout.cells(ws).len() as u32;
        // Fixed frame: sliding must not change the preview's size (the
        // settings list below would reflow under the finger).
        let (w, h, pad) = (160.0, 224.0, 8.0);
        let dock_rows = self.layout.ws_dock(self.current_ws()).rows as f32;
        let grid_h = h - 2.0 * pad - 16.0 - 4.0 - dock_rows * ((w - 2.0 * pad) / icons.max(1) as f32).min(24.0);
        let cell = ((w - 2.0 * pad) / cols as f32).min(grid_h / rows as f32);
        let dot = |on: bool, sz: f32| {
            div().size(px((sz * 0.7).max(2.0))).m(px(sz * 0.15)).rounded(px(sz * 0.2)).bg(if on { c(t.accent()) } else { ca(t.text_dim(), 0x50) })
        };
        // The shown grid page as home draws it (top-anchored): pins in their
        // own cells, widgets as tinted spans. While the columns slider is
        // dragged to another count, the pins reflow in reading order from the
        // first row they use (what the regrid keeps), widgets stay put.
        let mut occ = vec![0u8; (rows * cols) as usize]; // 0 free, 1 pin, 2 widget
        let mut mark = |r: u32, k: u32, v: u8| {
            if r < rows && k < cols {
                occ[(r * cols + k) as usize] = v;
            }
        };
        for wd in self.layout.page_widgets(ws) {
            if let Some(p) = wd.at {
                // cols = 0: a full-width Tang widget (wordmark, Lowdown).
                let wc = if wd.cols == 0 { cols } else { wd.cols as u32 };
                for r in p.row..p.row + wd.rows as u32 {
                    for k in p.col..p.col + wc {
                        mark(r, k, 2);
                    }
                }
            }
        }
        let cells = self.layout.cells(ws);
        if cols == self.layout.columns {
            for cl in cells {
                mark(cl.row, cl.col, 1);
            }
        } else {
            let mut pins: Vec<(u32, u32)> = cells.iter().map(|cl| (cl.row, cl.col)).collect();
            pins.sort();
            let mut i = pins.first().map_or(0, |p| p.0 * cols);
            for _ in 0..n {
                while i < rows * cols && occ[i as usize] != 0 {
                    i += 1;
                }
                if i >= rows * cols {
                    break;
                }
                occ[i as usize] = 1;
            }
        }
        let wdot = |sz: f32| div().size(px((sz * 0.7).max(2.0))).m(px(sz * 0.15)).rounded(px(sz * 0.2)).border_1().border_color(c(t.accent()));
        let mut grid = div().flex().flex_col();
        for r in 0..rows {
            let mut row = div().flex();
            for k in 0..cols {
                row = match occ[(r * cols + k) as usize] {
                    1 => row.child(dot(true, cell)),
                    2 => row.child(wdot(cell)),
                    _ => row.child(dot(false, cell)),
                };
            }
            grid = grid.child(row);
        }
        let slot = ((w - 2.0 * pad) / icons as f32).min(24.0);
        let mut dock = div().flex().flex_col().pt_1();
        for _ in 0..self.layout.ws_dock(self.current_ws()).rows {
            dock = dock.child(div().flex().children((0..icons).map(|_| dot(true, slot))));
        }
        div()
            .px_4()
            .py_2()
            .flex()
            .justify_center()
            .child(
                div().w(px(w)).h(px(h)).p(px(pad)).rounded(px(20.0)).relative().map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(20.0, tang_ui::skin::Kind::Well)) } else { d.border_2().border_color(c(t.text())).bg(ca(t.bg(), 0x80)) })
                    .flex().flex_col().items_center().child(div().h(px(16.0))).child(grid).child(div().flex_1())
                    .child(div().flex().flex_col().items_center().child(dock)),
            )
            .into_any_element()
    }

    fn slider_value_at(&self, key: SliderKey, x: f32, min: u32, max: u32) -> u32 {
        let Some(&(x0, w)) = self.slider_track.borrow().get(&key) else { return min };
        let f = ((x - x0) / w.max(1.0)).clamp(0.0, 1.0);
        min + (f * (max - min) as f32).round() as u32
    }

    fn apply_slider(&mut self, key: SliderKey, v: u32, cx: &mut Context<Self>) {
        match key {
            SliderKey::Cols => {
                if v != self.layout.columns {
                    self.set_columns(v, cx);
                }
            }
            SliderKey::DrawerCols => {
                if v != self.layout.drawer_cols() {
                    self.layout.drawer_columns = v;
                    self.drawer_icons_requested = false;
                    self.save_layout(cx);
                }
            }
            SliderKey::DockIcons => {
                let d = self.layout.ws_dock(self.current_ws()).clone();
                if v != d.icons_per_row {
                    self.set_dock(v, d.rows, cx);
                }
            }
            SliderKey::ReadRate => self.feed_set_read_rate(v as f32 / 10.0, cx),
        }
    }

    /// Stepped slider: tick per value, value in `accent`, end labels min and
    /// "Fit (N)", one-line hint. Tap or drag; applied on release.
    fn slider(&self, key: SliderKey, min: u32, max: u32, value: u32, title: &'static str, hint: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active();
        let max = max.max(min + 1);
        let shown = match self.slider_pending {
            Some((k, v)) if k == key => v,
            _ => value.clamp(min, max),
        };
        let frac = (shown - min) as f32 / (max - min) as f32;
        let track = self.slider_track.clone();
        let ticks = (min..=max).filter(|v| key != SliderKey::ReadRate || v % 10 == 0 || *v == min).map(|v| {
            let f = (v - min) as f32 / (max - min) as f32;
            div().absolute().top(px(20.0)).left(gpui::relative(f)).ml(px(-1.0)).w(px(2.0)).h(px(8.0)).bg(ca(t.text_dim(), 0xa0)).into_any_element()
        });
        div()
            .px_4()
            .py_1()
            .flex()
            .flex_col()
            .child(
                div().flex().items_center()
                    .child(div().flex_1().text_color(c(t.text())).child(title))
                    // C33: the readout rolls (P5) in a fixed box; the thumb stays 1:1.
                    .child({
                        let (n, l) = self.fx.slider[key as usize].sequenced(&self.fx.a, self.fx.ds());
                        let n = if *n == 0 { shown } else { *n };
                        let text = if key == SliderKey::ReadRate { rate_label_tenths(n) } else if n == max { format!("{n} (Fit)") } else { n.to_string() };
                        div().overflow_hidden().child(tang_ui::enter::wrap(div().relative(), &l).text_color(c(t.accent())).child(text))
                    }),
            )
            .child(
                div()
                    .id(("slider", key as usize))
                    .relative()
                    .children(self.a11y.mark(format!("slider/{}", key as usize), tang_core::a11y::Role::View, if key == SliderKey::ReadRate { format!("{title}, {}", rate_label_tenths(shown)) } else { format!("{title}, {shown}{}", if shown == max { " (Fit)" } else { "" }) }, 0))
                    // 48 dp tall: the whole strip is the touch target (was 32).
                    .h(px(48.0))
                    .mx_2()
                    .child({
                        // Pans are matched by their start position here: GPUI's
                        // element scroll listeners follow hover, which on touch
                        // is the last tap, not this slider.
                        let entity = cx.entity().downgrade();
                        canvas(|_, _, _| {}, move |b, _, window, _| {
                            track.borrow_mut().insert(key, (b.origin.x.into(), b.size.width.into()));
                            let entity = entity.clone();
                            window.on_mouse_event(move |e: &ScrollWheelEvent, phase, _w, cx| {
                                if !phase.bubble() || !b.contains(&e.position) {
                                    return;
                                }
                                let Some(entity) = entity.upgrade() else { return };
                                cx.stop_propagation();
                                entity.update(cx, |v, cx| {
                                    let dx: f32 = e.delta.pixel_delta(px(16.0)).x.into();
                                    let x0: f32 = e.position.x.into();
                                    let ended = matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
                                    if v.slider_done == Some(e.position) {
                                        // Momentum of a pan already applied: swallow it.
                                        if ended {
                                            v.slider_done = None;
                                        }
                                        return;
                                    }
                                    v.slider_last = Instant::now();
                                    if v.slider_drag.is_some_and(|(k, sx, _)| k != key || sx != x0) {
                                        v.slider_drag = None;
                                    }
                                    v.slider_start = Some(e.position);
                                    let (_, sx, acc) = v.slider_drag.get_or_insert((key, x0, 0.0));
                                    *acc += dx;
                                    let x = *sx + *acc;
                                    let val = v.slider_value_at(key, x, min, max);
                                    if v.slider_pending != Some((key, val)) {
                                        v.buzz(actions::Haptic::ClockTick);
                                        v.slider_pending = Some((key, val));
                                    }
                                    if ended {
                                        v.slider_done = Some(e.position);
                                        v.slider_drag = None;
                                        v.slider_pending = None;
                                        v.apply_slider(key, val, cx);
                                    }
                                    cx.notify();
                                });
                            });
                        })
                        .absolute()
                        .inset_0()
                    })
                    .child(if tang_ui::skin::on() { div().absolute().top(px(14.0)).left(px(-8.0)).right(px(-8.0)).h(px(16.0)).child(tang_ui::skin::piece(8.0, tang_ui::skin::Kind::Well)) } else { div().absolute().top(px(20.0)).left_0().right_0().h(px(4.0)).rounded(px(2.0)).bg(ca(t.text_dim(), 0x60)) })
                    .child(div().absolute().top(px(20.0)).left_0().w(gpui::relative(frac)).h(px(4.0)).rounded(px(2.0)).bg(c(t.accent())))
                    .children(ticks)
                    .child(div().absolute().top(px(12.0)).left(gpui::relative(frac)).ml(px(-10.0)).size(px(20.0)).rounded(px(10.0)).bg(c(t.accent())).when(!tang_ui::skin::on(), |d| d.border_2().border_color(c(t.text()))))
                    .on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, _w, cx| {
                        let val = v.slider_value_at(key, e.position.x.into(), min, max);
                        v.slider_pending = None;
                        v.apply_slider(key, val, cx);
                        cx.notify();
                    }))
            )
            .child(
                div().flex().mx_2().ty(Type::Details).text_color(c(t.text_dim()))
                    .child(div().flex_1().child(if key == SliderKey::ReadRate { rate_label_tenths(min) } else { min.to_string() }))
                    .child(if key == SliderKey::ReadRate { rate_label_tenths(max) } else { format!("Max ({max})") }),
            )
            .child(div().mx_2().pt_1().ty(Type::Details).text_color(c(t.text_dim())).child(hint))
            .into_any_element()
    }

    /// Crash-loop fallback: an alphabetical list that only launches apps.
    /// Theme-independent and high contrast (design: Safe mode), so a broken
    /// theme or wallpaper can't make it unreadable.
    fn safe_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = safe_theme().clone();
        let scale = window.scale_factor();
        let [top, _, _, _, _] = self.insets.map(|v| v / scale);
        let bottom = self.bottom_inset(scale);
        let query = self.safe_query.text().to_string();
        let entries = drw::entries(&self.apps, &query, false, |a| self.config.search.is_hidden(&a.id));
        // Section letters ride in the list as their own keyed rows.
        let mut keys: Vec<AppId> = Vec::with_capacity(entries.len() + 27);
        let mut last = None;
        for &i in &entries {
            let s = drw::section(&self.apps[i].label);
            if last != Some(s) {
                keys.push(AppId(format!("{SAFE_SEC}{s}")));
                last = Some(s);
            }
            keys.push(self.apps[i].id.clone());
        }
        // C27 (P4): rows insert / leave / FLIP as apps come and go (fixed height: slot = index).
        self.safe_flip.set_grid(1, 0.0, SAFE_ROW_H);
        let sig = tkey(keys.iter().map(|k| &k.0).collect::<Vec<_>>());
        let srows: Vec<(AppId, tang_ui::flip::RowFx)> = if self.safe_flip.quiet(sig) {
            keys.iter().map(|k| (k.clone(), tang_ui::flip::RowFx::REST)).collect()
        } else {
            let (srows, smoving) = self.safe_flip.frame(&keys, Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
            if smoving {
                window.request_animation_frame();
            }
            srows
        };
        let rows: Vec<AnyElement> = srows
            .iter()
            .map(|(sid, fx)| {
                let fx = *fx;
                let slot = || div().flex_none().h(px(SAFE_ROW_H * fx.grow)).into_any_element();
                if fx.leaving {
                    return slot();
                }
                let shell = |id: gpui::ElementId| {
                    div().id(id).relative().left(px(fx.dx)).top(px(fx.dy)).opacity(fx.alpha).max_h(px(SAFE_ROW_H * fx.grow)).overflow_hidden().h(px(SAFE_ROW_H)).flex_none()
                };
                if let Some(letter) = sid.0.strip_prefix(SAFE_SEC) {
                    return shell(gpui::ElementId::Name(format!("safe-sec-{letter}").into()))
                        .px(px(24.0)).pb(px(4.0)).flex().items_end()
                        .ty(Type::Label).font_weight(gpui::FontWeight::BOLD).text_color(c(t.text()))
                        .child(letter.to_string())
                        .into_any_element();
                }
                let Some(&i) = self.by_id.get(sid) else { return slot() };
                let id = self.apps[i].id.clone();
                let label = self.apps[i].label.clone();
                let initial = drw::section(&label).to_string();
                shell(("safe", i).into())
                    .children(self.a11y.mark(format!("safe/{}", id.0), tang_core::a11y::Role::Button, label.to_string(), tang_core::a11y::flag::CLICKABLE))
                    .px(px(24.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .text_color(c(t.text()))
                    .active(|d| d.bg(c(t.surface())))
                    .child(div().flex_none().size(px(36.0)).rounded(px(18.0)).bg(c(tang_theme::Rgb(0xDDDDDD))).flex().items_center().justify_center().ty(Type::P).font_weight(gpui::FontWeight::BOLD).child(initial))
                    .child(div().flex_1().min_w_0().ty(Type::P).truncate().child(label))
                    .on_click(cx.listener(move |v, e: &gpui::ClickEvent, w, cx| {
                        let width: f32 = w.viewport_size().width.into();
                        v.launch_id(&id, e.position().y.into(), w.scale_factor(), width, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        // Presences changed during this render (after the clock's request) still animate.
        if self.fx.needs_frame() {
            window.request_animation_frame();
        }
        let empty = query.is_empty();
        let editing = self.focused == Some(FocusedField::SafeSearch);
        let ph = "Search apps";
        let search = div()
            .id("safe-search")
            .relative()
            .children(self.a11y.mark("safe-search", tang_core::a11y::Role::EditText, if empty { ph.to_string() } else { query.clone() }, tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::EDITABLE | if editing { tang_core::a11y::flag::FOCUSED } else { 0 }))
            .mx(px(16.0))
            .mt(px(20.0))
            .mb(px(8.0))
            .h(px(48.0))
            .flex_none()
            .px(px(18.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .rounded(px(24.0))
            .bg(c(t.surface()))
            .border(px(1.5))
            .border_color(c(t.text()))
            .ty(Type::P)
            .child(div().flex_none().child(tang_ui::glyph::glyph_at(tang_ui::glyph::Glyph::Search, c(t.text()), 20.0)))
            .child(div().flex_1().min_w_0().child(if editing {
                let style = tang_ui::text_field::TextFieldStyle::on(&t, t.text(), t.text_dim());
                self.text_field_el("safe-search-field", FocusedField::SafeSearch, &style, ph, cx)
            } else if empty {
                div().text_color(c(t.text_dim())).child(ph).into_any_element()
            } else {
                div().text_color(c(t.text())).truncate().child(query.clone()).into_any_element()
            }))
            .on_click(cx.listener(|v, _, _w, cx| {
                v.focus_field(FocusedField::SafeSearch);
                cx.notify();
            }));
        let retry = tang_ui::button("safe-retry", "Try again").fill(tang_ui::ButtonFill::Text).split();
        let report = tang_ui::button("safe-report", "Report").outlined().split();
        let (rid, rlabel) = retry.id_label();
        let (pid, plabel) = report.id_label();
        let card = div()
            .id("safe-card")
            .mx(px(16.0))
            .mt(px(16.0))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .rounded(px(16.0))
            .border(px(2.0))
            .border_color(c(t.text()))
            .bg(c(t.bg()))
            .child(
                div().flex().gap(px(12.0)).items_start()
                    .child(div().flex_none().child(tang_ui::glyph::glyph_at(tang_ui::glyph::Glyph::Warning, c(t.text()), 28.0)))
                    .child(div().flex_1().min_w_0().ty(Type::P).text_color(c(t.text())).child("Tang crashed a few times, so here's the plain list. We'll fix our shit.")),
            )
            .child(
                tang_ui::button_pair()
                    .child(retry.render(&t).children(self.a11y.mark(rid.to_string(), tang_core::a11y::Role::Button, rlabel.to_string(), tang_core::a11y::flag::CLICKABLE))
                        .on_click(cx.listener(|v, _, _w, cx| {
                            if v.focused == Some(FocusedField::SafeSearch) {
                                v.blur_field();
                            }
                            v.safe_query.set_text("");
                            v.safe_mode = false;
                            let _ = tang_core::config::save(&v.paths.guard, &tang_core::guard::Guard::default());
                            cx.notify();
                        })))
                    .child(report.render(&t).children(self.a11y.mark(pid.to_string(), tang_core::a11y::Role::Button, plabel.to_string(), tang_core::a11y::flag::CLICKABLE))
                        .on_click(cx.listener(|v, _, _w, _cx| v.safe_report()))),
            );
        div()
            .id("root")
            .size_full()
            .bg(c(t.bg()))
            .pt(px(top))
            .pb(px(bottom))
            .flex()
            .flex_col()
            .child(card)
            .child(search)
            .child(div().id("safe-list").flex_1().min_h_0().overflow_y_scroll().children(rows))
    }

    /// Safe mode's Report: share a plain-text crash report (version, the
    /// guard's recent unstable starts) through the system share sheet.
    fn safe_report(&self) {
        let guard = std::fs::read_to_string(&self.paths.guard).unwrap_or_default();
        let text = safe_report_text(env!("CARGO_PKG_VERSION"), &guard);
        if !tang_android_bridge::feed::share_text("Tang crash report", &text) {
            actions::toast("Couldn't open sharing.");
        }
    }

    /// The ✓ key in safe mode's search: launch the top match.
    pub(super) fn safe_submit(&mut self, window: &Window, cx: &mut Context<Self>) {
        let entries = drw::entries(&self.apps, self.safe_query.text(), false, |a| self.config.search.is_hidden(&a.id));
        self.blur_field();
        if let Some(&i) = entries.first() {
            let id = self.apps[i].id.clone();
            let width: f32 = window.viewport_size().width.into();
            let h: f32 = window.viewport_size().height.into();
            self.launch_id(&id, h / 2.0, window.scale_factor(), width, cx);
        }
    }

    fn apply_icon_shape(&mut self, shape: u8, cx: &mut Context<Self>) {
        // The shape belongs to the shown workspace's look.
        let key = self.look_key_for(None);
        if self.look_at(&key).shape != Some(shape) {
            self.edit_look(&key, |l| l.shape = Some(shape));
        }
        if self.set_icon_shape_value(shape, false) {
            self.save_layout(cx);
        }
    }

    /// Set the Icon shape setting and re-mask every icon; `layout_dirty`
    /// carries the save (a theme apply has no `cx`). `staged`: the icons on
    /// screen were already rendered with this mask (a staged theme switch),
    /// so keep them instead of re-requesting. False if unchanged.
    pub(super) fn set_icon_shape_value(&mut self, shape: u8, staged: bool) -> bool {
        if self.layout.home.icon_shape == shape {
            return false;
        }
        self.layout.home.icon_shape = shape;
        self.layout_dirty = true;
        apply_tile_shape(shape);
        actions::set_icon_shape(shape);
        if staged {
            return true;
        }
        // Redraw every icon with the new mask (the cache key includes it).
        self.icons.clear();
        self.card_icons.borrow_mut().clear();
        self.last_icon_query = None;
        self.drawer_icons_requested = false;
        self.rebuild(false);
        true
    }

    /// Icon shape picker (Pixel: Wallpaper & style → Icon shape).
    fn shape_picker_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.shape_picker {
            return None;
        }
        let t = self.themes.active();
        let sys = actions::system_icon_corner();
        let shapes = tang_theme::bundle::IconShape::ALL;
        let cur = self.layout.home.icon_shape;
        let opts: Vec<AnyElement> = shapes
            .iter()
            .enumerate()
            .map(|(n, shape)| {
                let s = 48.0;
                // System: the system mask's measured corner.
                let ts = shape.corners(1.0).map_or_else(|| tang_ui::IconShape::round(sys), |corners| tang_ui::IconShape { corners });
                let swatch = tang_ui::shape_fill(div().relative().size(px(s)), s, c(t.accent()), ts);
                let name = shape.name();
                let on = cur as usize == n;
                // TalkBack / uiautomator: the literal name, selected state.
                let ax = self.a11y.mark(
                    format!("shape/{n}"),
                    tang_core::a11y::Role::Button,
                    name,
                    tang_core::a11y::flag::CLICKABLE | if on { tang_core::a11y::flag::SELECTED } else { 0 },
                );
                div()
                    .id(("shape", n))
                    .relative()
                    .children(ax)
                    .w(px(96.0))
                    .py_2()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .rounded(px(16.0))
                    .when(on, |d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(16.0, tang_ui::skin::Kind::Well)) } else { d.bg(c(popup::muted(t))) })
                    .child(swatch)
                    .child(div().ty(Type::Details).text_color(c(t.text())).child(name))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        v.apply_icon_shape(n as u8, cx);
                        v.shape_picker = false;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .id("shape-scrim")
                .children(self.a11y.mark(format!("{}shape", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_SHEET, tang_core::a11y::flag::DISMISSABLE))
                .absolute()
                .inset_0()
                .occlude()
                .bg(tang_ui::scrim(tang_theme::Rgb(0), 0x60))
                .flex()
                .flex_col()
                .justify_end()
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.shape_picker = false;
                    cx.notify();
                }))
                .child(
                    tang_ui::card(t)
                        .id("shape-card")
                        .m_3()
                        .p_3()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().px_2().text_color(c(t.text())).child(tang_core::a11y::HM_SHAPE))
                        .child(div().flex().flex_wrap().justify_center().children(opts)),
                )
                .into_any_element(),
        )
    }

    fn drawer_open(&self) -> bool {
        self.drawer.pos > 0.001 || self.drawer.target > 0.0
    }

    /// Closing keeps the query: the pill carries it back to search.
    fn close_drawer(&mut self) {
        self.drawer = Spring::new(self.drawer.pos, self.drawer.vel, 0.0);
        self.pinned_grid = None;
        self.scrub = None;
        self.sheet = None;
    }

    fn drawer_entries(&self) -> Vec<usize> {
        let cfg = &self.config.search;
        // Tabs split the list by profile once there's more than one (filtering
        // searches every profile, like Pixel).
        let tabs = self.drawer_tabs().len() > 1 && self.search.text().is_empty();
        let tab = self.drawer_tab;
        let hide = |a: &LApp| {
            cfg.is_hidden(&a.id)
                || a.locked_away()
                || (tabs
                    && match tab {
                        DrawerTab::Personal => a.work || a.private,
                        DrawerTab::Work => !a.work,
                        DrawerTab::Private => !a.private,
                    })
        };
        // Everything the result depends on: query, T9, tab, and the apps and
        // settings (`find_changed`).
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.search.text().hash(&mut h);
            (cfg.t9, self.find.rev, tabs, tab as usize).hash(&mut h);
            h.finish()
        };
        if let Some((k, v)) = self.drawer_entries_memo.borrow().as_ref() {
            if *k == key {
                return v.clone();
            }
        }
        let v = drw::entries(&self.apps, self.search.text(), cfg.t9, hide);
        *self.drawer_entries_memo.borrow_mut() = Some((key, v.clone()));
        v
    }

    /// Grid label for `name` in a `cell_w` cell (memoized; see `label_memo`).
    fn grid_label_memo(&self, name: &str, cell_w: f32, cx: &mut Context<Self>) -> Option<String> {
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            name.hash(&mut h);
            cell_w.to_bits().hash(&mut h);
            tang_ui::font_scale().to_bits().hash(&mut h);
            h.finish()
        };
        if let Some((n, out)) = self.label_memo.borrow().get(&key) {
            if n == name {
                return out.clone();
            }
        }
        let ts = cx.text_system().clone();
        let fits = |s: &str| tang_ui::label_fits(tang_ui::measure_cx(&ts, s, Type::P), cell_w);
        let out = match lay::grid_label(name, cell_w, fits) {
            Label::Full(s) | Label::Truncated(s) => Some(s),
            Label::None => None,
        };
        let mut m = self.label_memo.borrow_mut();
        if m.len() > 4096 {
            m.clear();
        }
        m.insert(key, (name.to_string(), out.clone()));
        out
    }

    /// Which profile tabs exist: Personal always, Work with a work profile,
    /// Private with a private space (locked or not).
    fn drawer_tabs(&self) -> Vec<DrawerTab> {
        let mut v = vec![DrawerTab::Personal];
        if self.raw.iter().any(|r| r.flags & tang_android_bridge::raw::FLAG_WORK != 0) {
            v.push(DrawerTab::Work);
        }
        if self.profile_facts.private.is_some() || self.raw.iter().any(|r| r.flags & tang_android_bridge::raw::FLAG_PRIVATE != 0) {
            v.push(DrawerTab::Private);
        }
        v
    }

    /// Tab bar + the selected tab's profile control (Pause work apps / Lock).
    fn drawer_tabs_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tabs = self.drawer_tabs();
        if tabs.len() < 2 || !self.search.text().is_empty() {
            return None;
        }
        let t = self.themes.active();
        let work_serial = self.raw.iter().find(|r| r.flags & tang_android_bridge::raw::FLAG_WORK != 0).map(|r| r.serial);
        let work_paused = self.raw.iter().any(|r| r.flags & tang_android_bridge::raw::FLAG_WORK != 0 && r.flags & tang_android_bridge::raw::FLAG_QUIET != 0);
        let private_locked = self.profile_facts.private.unwrap_or(false);
        let v2 = tang_ui::skin::on();
        let bar = div().flex().mx_4().map(|d| if v2 { d.relative().h(px(48.0)).rounded(px(24.0)).child(tang_ui::skin::piece(24.0, tang_ui::skin::Kind::Well)) } else { d.rounded(px(16.0)).border_2().border_color(c(t.text())).overflow_hidden() }).children(tabs.iter().map(|&tab| {
            let on = tab == self.drawer_tab;
            let label = match tab {
                DrawerTab::Personal => "Personal",
                DrawerTab::Work => "Work",
                DrawerTab::Private => "Private",
            };
            div()
                .id(("drawer-tab", tab as usize))
                .flex_1()
                .h(px(if v2 { 48.0 } else { 36.0 }))
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .ty(Type::P)
                .when(on, |d| if v2 { d.child(div().absolute().inset(px(4.0)).child(tang_ui::skin::piece(20.0, tang_ui::skin::Kind::Pill))) } else { d.bg(c(t.accent())) })
                .text_color(c(match (on, v2) { (true, true) => t.accent(), (true, false) => t.bg(), _ => t.text() }))
                .child(label)
                .on_click(cx.listener(move |v, _, _w, cx| {
                    v.drawer_tab = tab;
                    v.drawer_scroll.set_offset(gpui::Point::default());
                    v.drawer_icons_requested = false;
                    cx.notify();
                }))
                .into_any_element()
        }));
        let control: Option<AnyElement> = match self.drawer_tab {
            DrawerTab::Work => work_serial.map(|serial| {
                let label = if work_paused { "Turn on work apps" } else { "Pause work apps" };
                div().id("work-toggle").mx_4().mt_2().h(px(40.0)).px_3().flex().items_center().justify_center().rounded(px(20.0)).relative()
                    .map(|d| if v2 { d.child(tang_ui::skin::piece(20.0, tang_ui::skin::Kind::Raised)) } else { d.bg(c(popup::muted(t))) }).ty(Type::P).text_color(c(t.text())).child(label)
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        let ok = if work_paused { actions::unpause_profile(serial) } else { actions::pause_profile(serial) };
                        if !ok {
                            actions::toast("Work apps won't budge. Make Tang your home first.");
                        }
                        // The profile-state change relists on its own (Phase 3 hash check); ask now too.
                        v.apps_dirty = true;
                        v.relist(cx);
                        cx.notify();
                    }))
                    .into_any_element()
            }),
            DrawerTab::Private => Some(
                div().id("private-toggle").mx_4().mt_2().h(px(40.0)).px_3().flex().items_center().justify_center().rounded(px(20.0)).relative()
                    .map(|d| if v2 { d.child(tang_ui::skin::piece(20.0, tang_ui::skin::Kind::Raised)) } else { d.bg(c(popup::muted(t))) }).ty(Type::P).text_color(c(t.text()))
                    .child(if private_locked { "Unlock private space" } else { "Lock private space" })
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        if !actions::set_private_locked(!private_locked) {
                            actions::toast("Stash won't budge. Dang!");
                        }
                        v.apps_dirty = true;
                        v.relist(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
            DrawerTab::Personal => None,
        };
        Some(div().flex().flex_col().flex_none().mb_2().child(tang_ui::skin::on_surface(tang_ui::skin::Surface::Drawer)).child(bar).children(control).child(tang_ui::skin::on_surface(tang_ui::skin::Surface::Paper)).into_any_element())
    }

    /// One pan step on the sheet (opening from home or closing from the top).
    /// Returns whether the event was consumed.
    fn sheet_pan(&mut self, e: &ScrollWheelEvent, vh: f32, opening: bool) -> bool {
        if self.sheet_ignore == Some(e.position) {
            // Post-release momentum of the pan that already decided; the grid
            // under it must not scroll either.
            if let Some(o) = self.pinned_grid {
                self.drawer_scroll.set_offset(o);
            }
            if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.sheet_ignore = None;
                self.pinned_grid = None;
            }
            return true;
        }
        self.sheet_ignore = None;
        let dy: f32 = e.delta.pixel_delta(px(16.0)).y.into();
        if self.sheet.is_none() {
            // A new pan: opening needs a start above the gesture inset and a
            // first move upward; closing a first move downward.
            let y: f32 = e.position.y.into();
            if (opening && (dy >= 0.0 || y > vh - self.gesture_bottom)) || (!opening && dy <= 0.0) {
                return false;
            }
            self.sheet = Some(SheetTrack { start: e.position, base: self.drawer.pos, accum: 0.0, samples: Default::default() });
            self.pinned_grid = Some(if opening { gpui::Point::default() } else { self.drawer_scroll.offset() });
        }
        if let Some(o) = self.pinned_grid {
            // Pan steps landing on the drawer also reach its grid first.
            self.drawer_scroll.set_offset(o);
        }
        let Some(t) = &mut self.sheet else { return false };
        if t.start != e.position {
            // A different pan: settle this one where it is closest.
            let pos = self.drawer.pos;
            self.drawer = Spring::new(pos, 0.0, if pos > 0.5 { 1.0 } else { 0.0 });
            self.sheet = None;
            self.pinned_grid = None;
            return false;
        }
        let now = Instant::now();
        t.accum += dy;
        t.samples.push_back((now, dy));
        while t.samples.front().is_some_and(|(at, _)| now.duration_since(*at) > Duration::from_millis(100)) {
            t.samples.pop_front();
        }
        // Finger up (dy < 0) opens: the sheet tracks it 1:1.
        let pos = (t.base - t.accum / vh).clamp(0.0, 1.0);
        self.drawer = Spring::new(pos, 0.0, pos);
        if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            let span = t.samples.front().map(|(at, _)| now.duration_since(*at).as_secs_f32()).unwrap_or(0.0).max(0.016);
            let v_px = -t.samples.iter().map(|(_, d)| d).sum::<f32>() / span;
            let open = motion::should_open(pos, v_px, self.fling.max(50.0));
            self.drawer = Spring::new(pos, v_px / vh, if open { 1.0 } else { 0.0 });
            if open {
                self.buzz(actions::Haptic::ClockTick);
            }
            self.sheet = None;
            self.sheet_ignore = Some(e.position);
        }
        true
    }

    fn rail_scrub(&mut self, y: f32, sections: &[(char, usize)], cols: usize) {
        let (_, top, bottom) = self.rail;
        let c = drw::rail_letter(y - top, (bottom - top).max(1.0));
        if self.scrub.as_ref().is_some_and(|s| s.letter == c) {
            return;
        }
        if let Some(s) = &mut self.scrub {
            s.letter = c;
        }
        if let Some(k) = drw::scroll_target(sections, c) {
            self.drawer_scroll.scroll_to_top_of_item(k / cols.max(1) + self.suggest_rows);
        }
        self.buzz(actions::Haptic::ClockTick);
    }

    /// The drawer sheet: filter pill, A–Z grid, rail. `p` = open progress.
    fn drawer_view(&mut self, vw: f32, vh: f32, top: f32, bottom: f32, left: f32, right: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        // The sheet's 2 dp border on both sides takes width too: without it the
        // last column ran 4 dp under the rail (font 2.0 audit).
        let gw = vw - left - right - RAIL_W - 4.0;
        let cols = lay::clamp_columns(self.layout.drawer_cols(), gw + 24.0);
        let cell_w = (gw - 12.0) / cols as f32;
        let icon = lay::grid_icon(cell_w);
        let labels = self.layout.home.drawer_labels && cell_w >= 40.0;
        let entries = self.drawer_entries();
        let sections = drw::sections(&self.apps, &entries);
        if !self.drawer_icons_requested && self.icon_px > 0 {
            self.drawer_icons_requested = true;
            let keys: Vec<IconKey> = entries
                .iter()
                .filter(|&&i| !self.icons.contains_key(&self.apps[i].id))
                .map(|&i| IconKey::new(&self.raw[i], self.icon_px))
                .collect();
            self.worker.request(keys, true);
        }
        let filtering = !self.search.text().is_empty();
        let dark = t.palette.mode == tang_theme::Mode::Dark;
        // Paper look: the recent apps, the rail and the scrub bubble are the
        // dock's liquid glass, drawn by the paper shader where they paint.
        let real_glass = emboss_proto::on();
        let gl_out = self.drawer_glass.clone();
        // `shape`: icon size whose shape the corners follow (r = padding round it); 0 = plain radius r.
        let glass = move |d: gpui::Div, r: f32, shape: f32| {
            if real_glass {
                let out = gl_out.clone();
                return d.child(canvas(|_, _, _| {}, move |b, _, window, _| {
                    let m = b.intersect(&window.content_mask().bounds);
                    let (w, h): (f32, f32) = (m.size.width.into(), m.size.height.into());
                    if w > 1.0 && h > 1.0 { out.borrow_mut().push([m.origin.x.into(), m.origin.y.into(), w, h, r, shape]) }
                }).absolute().inset_0());
            }
            let (tint, rim) = if dark { (gpui::hsla(0.08, 0.6, 0.94, 0.12), gpui::hsla(0.08, 0.6, 0.94, 0.28)) } else { (gpui::hsla(0.0, 0.0, 1.0, 0.45), gpui::hsla(0.0, 0.0, 1.0, 0.75)) };
            d.bg(tint).border(px(1.5)).border_color(rim).shadow(vec![gpui::BoxShadow { color: gpui::hsla(0.0, 0.0, 0.0, if dark { 0.35 } else { 0.12 }), offset: gpui::point(px(0.0), px(4.0)), blur_radius: px(12.0), spread_radius: px(0.0), inset: false }])
        };
        // Sections by first letter: each starts a new row (padding slots
        // after the previous one), under its own header. Filtering drops
        // the sections (one plain grid of matches).
        let mut slots: Vec<Option<usize>> = Vec::with_capacity(entries.len() + 32);
        let mut sec_slots: Vec<(char, usize)> = Vec::with_capacity(sections.len());
        {
            let starts: std::collections::HashMap<usize, char> = sections.iter().map(|(c, k)| (*k, *c)).collect();
            for (k, &i) in entries.iter().enumerate() {
                if let (false, Some(&ch)) = (filtering, starts.get(&k)) {
                    while slots.len() % cols as usize != 0 { slots.push(None) }
                    sec_slots.push((ch, slots.len()));
                }
                slots.push(Some(i));
            }
        }
        let first_of: std::collections::HashMap<usize, char> = sec_slots.iter().map(|(c, k)| (*k, *c)).collect();
        let match_count = entries.len();
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.search.text().is_empty() {
            // Pixel's suggested-apps row: most used right now.
            let now = now();
            let mut top: Vec<usize> = entries.iter().copied().filter(|&i| self.state.usage.score(&self.apps[i].id, now) > 0.0).collect();
            top.sort_by(|a, b| {
                let (sa, sb) = (self.state.usage.score(&self.apps[*a].id, now), self.state.usage.score(&self.apps[*b].id, now));
                sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
            });
            top.truncate(cols as usize);
            if !top.is_empty() {
                // Recent apps on a full-width glass panel (under the rail's
                // column too), icons only, centred.
                let rw = (gw - 12.0 + RAIL_W - 12.0) / cols as f32;
                let mut row = glass(div().relative().flex().flex_none().items_center().mr(px(12.0 - RAIL_W)).mb(px(RECENT_GAP)).py_3().rounded(px(20.0)), 12.0, icon);
                for (j, &i) in top.iter().enumerate() {
                    let item = Item::App(self.apps[i].id.clone());
                    row = row.child(
                        div().w(px(rw)).flex().flex_col().items_center()
                            .child(self.tile(("suggest", j), &item, lay::Source::External, icon, rw, false, cx)),
                    );
                }
                rows.push(row.into_any_element());
            }
        }
        self.suggest_rows = rows.len();
        // C8 (P4 grid): filtering / re-ranking FLIPs cells to their new slots,
        // new cells fade in (at most 2 deep), dropped ones fade out in place.
        // Typing stays immediate: only the cells animate.
        // Perf: slots come from the grid geometry (cell width, measured row
        // pitch), so cells carry no probes; with the same entries and nothing
        // moving the whole FLIP is skipped (no keys, no clones).
        let pitch = { let p = self.drawer_pitch.get(); if p[1] > p[0] { p[1] - p[0] } else { cell_w * 1.25 } };
        self.drawer_flip.set_grid(cols as usize, cell_w, pitch);
        let sig = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for o in &slots {
                match o { Some(i) => self.apps[*i].id.0.hash(&mut h), None => 0u8.hash(&mut h) }
            }
            cols.hash(&mut h);
            h.finish()
        };
        let quiet = self.drawer_flip.quiet(sig);
        let drawn: Vec<Option<(usize, tang_ui::flip::RowFx)>> = if quiet {
            slots.iter().map(|o| o.map(|i| (i, tang_ui::flip::RowFx::REST))).collect()
        } else {
            // Padding slots ride the FLIP as invisible keys, so slot maths match the layout.
            let keys: Vec<AppId> = slots.iter().enumerate().map(|(n, o)| o.map_or_else(|| AppId(format!("\u{1}pad{n}")), |i| self.apps[i].id.clone())).collect();
            let (flip_rows, flip_moving) = self.drawer_flip.frame(&keys, Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
            if flip_moving {
                self.icons_moving.set(true);
            }
            flip_rows.into_iter().map(|(id, fx)| self.by_id.get(&id).map(|&i| (i, fx))).collect()
        };
        let accent = c(t.accent());
        let paper_c = c(if emboss_proto::on() { t.bg() } else { t.surface() });
        // Rows more than half a screen away are one spacer of the height they
        // had last frame (every app's tile every frame was 10 ms on the 10a,
        // 2027-01-01). Not while cells move, nor for TalkBack, which reads them all.
        let rows_sig = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (sig, rows.len(), labels, filtering, [vw, vh, cell_w, icon, tang_ui::font_scale()].map(f32::to_bits)).hash(&mut h);
            h.finish()
        };
        let known = quiet && !self.a11y.on() && self.drawer_rows_sig.replace(rows_sig) == rows_sig;
        if !quiet { self.drawer_rows_sig.set(0) }
        let (view, off) = (self.drawer_scroll.bounds(), f32::from(self.drawer_scroll.offset().y));
        let n_top = rows.len();
        let heads = |r: usize| !filtering && first_of.contains_key(&(r * cols as usize));
        // Every row's height follows from its kind, so once each kind was measured
        // the rows out of sight are spacers from the first frame, and while cells
        // move (each opening after a search built every app, every frame).
        let hs = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (labels, cols, [vw, cell_w, icon, tang_ui::font_scale()].map(f32::to_bits)).hash(&mut h);
            let key = h.finish();
            let (k, mut hs) = self.drawer_rows_h.get();
            if k != key { hs = [f32::NAN; 3] }
            let n = drawn.len().div_ceil(cols as usize);
            if known && ((n_top > 0 && hs[0].is_nan()) || (0..n).any(|r| hs[1 + heads(r) as usize].is_nan())) {
                let mut seen = [f32::NAN; 3];
                let mut even = true;
                for ix in 0..n_top + n {
                    let kind = if ix < n_top { 0 } else { 1 + heads(ix - n_top) as usize };
                    let Some(h) = self.drawer_scroll.bounds_for_item(ix).map(|b| f32::from(b.size.height)) else { even = false; break };
                    if seen[kind].is_nan() { seen[kind] = h } else if (seen[kind] - h).abs() > 0.6 { even = false; break }
                }
                if even { for i in 0..3 { if !seen[i].is_nan() { hs[i] = seen[i] } } }
            }
            self.drawer_rows_h.set((key, hs));
            (!self.a11y.on() && n_top <= 1 && (n_top == 0 || !hs[0].is_nan()) && (0..n).all(|r| !hs[1 + heads(r) as usize].is_nan())).then_some(hs)
        };
        // What can be seen, in the list's own coordinates. At rest with room to
        // scroll in before the next build; a sliding sheet is built every frame.
        let (see_from, see_to) = {
            let pos = self.drawer.pos.clamp(0.0, 1.05);
            let list_top = (vh * (1.0 - pos)).max(-24.0) + top + SEARCH_MT + SEARCH_H + 8.0;
            let room = if pos > 0.99 { 0.35 } else { 0.05 } * vh;
            (-off - room, vh - list_top - off + room)
        };
        let built_at = (known || hs.is_some()).then_some(off);
        let mut next_y = if n_top > 0 { hs.map_or(0.0, |h| h[0]) } else { 0.0 };
        let far = |ix: usize| -> Option<gpui::Pixels> {
            let b = self.drawer_scroll.bounds_for_item(ix).filter(|_| known)?;
            let (y, h, vh) = (f32::from(b.origin.y - view.origin.y) + off, f32::from(b.size.height), f32::from(view.size.height));
            (y + h < -0.5 * vh || y > 1.5 * vh).then_some(b.size.height)
        };
        for (r, chunk) in drawn.chunks(cols as usize).enumerate() {
            let learnt = hs.map(|h| h[1 + heads(r) as usize]);
            let y = next_y;
            next_y += learnt.unwrap_or(0.0);
            // (The first two rows measure the row pitch.)
            let hidden = match learnt {
                Some(h) => {
                    let (lo, hi) = chunk.iter().flatten().fold((0.0f32, 0.0f32), |(a, b), (_, fx)| (a.min(fx.dy), b.max(fx.dy)));
                    (y + h + hi < see_from || y + lo > see_to).then_some(px(h))
                }
                None => far(rows.len()),
            };
            if let Some(h) = hidden.filter(|_| r > 1) {
                // motion: static (an off-screen slot keeper)
                rows.push(div().flex_none().h(h).into_any_element());
                continue;
            }
            let head = if filtering { None } else { first_of.get(&(r * cols as usize)).copied() };
            let mut row = div().relative().flex().flex_none().pb_5();
            if let Some(l) = head {
                // Section header: the letter, a raised paper bump under it.
                let (hi, lo) = if dark { (gpui::hsla(0.08, 0.3, 0.3, 0.55), gpui::hsla(0.0, 0.0, 0.0, 0.8)) } else { (gpui::hsla(0.0, 0.0, 1.0, 1.0), gpui::hsla(0.06, 0.25, 0.45, 0.45)) };
                row = row.pt(px(SECTION_H)).child(
                    div().absolute().top(px(SECTION_GAP)).left(px(4.0)).right(px(4.0)).flex().flex_col().gap(px(6.0))
                        .child(div().ty(Type::H3).text_color(accent).child(l.to_string()))
                        .child({
                            // A 4 dp bump, raised by the paper shader like the cards.
                            let bar = div().relative().h(px(4.0)).rounded(px(2.0));
                            if real_glass {
                                bar.child(feed_view::paper_bump(self.drawer_bumps.clone(), 2.0))
                            } else {
                                bar.bg(paper_c).shadow(vec![
                                    gpui::BoxShadow { color: hi, offset: gpui::point(px(0.0), px(-1.5)), blur_radius: px(2.0), spread_radius: px(0.0), inset: false },
                                    gpui::BoxShadow { color: lo, offset: gpui::point(px(0.0), px(1.5)), blur_radius: px(2.0), spread_radius: px(0.0), inset: false },
                                ])
                            }
                        }),
                );
            }
            for (j, slot) in chunk.iter().enumerate() {
                let k = r * cols as usize + j;
                let Some((i, fx)) = *slot else {
                    // motion: static (an empty slot ending a section's last row)
                    row = row.child(div().flex_none().w(px(cell_w)));
                    continue;
                };
                // Row pitch: the first cell of rows 0 and 1 report their y (Copy, no allocation).
                // motion: static (an invisible layout probe)
                let pitch_probe = (k == 0 || k == cols as usize).then(|| {
                    let cell = self.drawer_pitch.clone();
                    let row_ix = (k != 0) as usize;
                    canvas(move |b, _, _| { let mut p = cell.get(); p[row_ix] = f32::from(b.origin.y) - fx.dy; cell.set(p); }, |_, _, _, _| {}).absolute().inset_0()
                });
                let item = Item::App(self.apps[i].id.clone());
                // The section-letter band is padding; only a cell that starts
                // a section adds a node for its letter (an empty band div per
                // cell was ~70 layout nodes every drawer frame, 2026-12-03).
                let band = 0.0f32;
                // Band, letter, FLIP offset and pitch probe go on the tile's
                // own box (no cell wrapper div); `dim` is the tile's own
                // paused / dragged opacity.
                let cell: CellFx = Box::new(move |d, dim| {
                    d.justify_start()
                        .left(px(fx.dx))
                        .top(px(fx.dy))
                        .opacity(dim * fx.alpha)
                        .children(pitch_probe)
                });
                if fx.leaving {
                    // Fading out below the screen (filtering scrolls the grid
                    // to the top): nothing to see, so one spacer node holds
                    // its slot instead of a tile (2026-12-04 keytrace: the
                    // first key's frame built ~100 of these, 15 ms).
                    // motion: static (an invisible slot keeper)
                    if (r as f32) * pitch + fx.dy > vh {
                        row = row.child(div().flex_none().w(px(cell_w)).h(px((pitch - 8.0).max(0.0))));
                        continue;
                    }
                    // A cell fading out after a keystroke: the same pixels, no
                    // springs, long-press or probes (about half the layout
                    // nodes), and it no longer takes taps. The first key
                    // leaves most of the grid fading (2026-12-03 filter
                    // frame budget).
                    row = row.child(self.leaving_painted(i, icon, cell_w, (pitch - 8.0).max(0.0), labels, cell, cx));
                    continue;
                }
                row = row.child(self.tile_in(("drawer", k), &item, lay::Source::External, icon, cell_w, labels, Some(cell), Some(band), cx));
            }
            // A row whose height is known is laid out once, in its own box.
            let h = learnt.map(px).or_else(|| known.then(|| self.drawer_scroll.bounds_for_item(rows.len())).flatten().map(|b| b.size.height)).filter(|h| f32::from(*h) > 1.0);
            rows.push(match h { Some(h) => boxed(row.into_any_element()).w_full().h(h).flex_none().into_any_element(), None => row.into_any_element() });
        }
        if tang_android_bridge::keytrace::ON {
            let leaving = drawn.iter().flatten().filter(|(_, f)| f.leaving).count();
            tang_android_bridge::keytrace::mark("dv", format_args!("drawn={} leaving={} rows={} entries={}", drawn.len(), leaving, rows.len(), entries.len()));
        }
        let pill_h = SEARCH_H + SEARCH_MT + 8.0;
        let grid_top = top + pill_h;
        // The rail starts below the recent apps' glass.
        let rail_off = if self.suggest_rows > 0 { icon + 24.0 + 3.0 + RECENT_GAP } else { 8.0 };
        self.rail = (vw - right - RAIL_W, grid_top + rail_off, vh - bottom - 16.0);
        let present: std::collections::HashSet<char> = sections.iter().map(|(c, _)| *c).collect();
        let scrub_letter = self.scrub.as_ref().map(|s| s.letter);
        let fade = |a: u8| ca(t.surface(), a);
        let empty = entries.is_empty();
        let filter_q = self.search.text().to_string();
        let sections_rail = sec_slots.clone();
        let sections_tap = sec_slots.clone();
        let cols_u = cols as usize;
        let rail_top = self.rail.1;
        let pos = self.drawer.pos.clamp(0.0, 1.05);
        // `bg` scrim over home: ~30 % mid-swipe, 40 % open.
        let scrim = (0.4 * pos.clamp(0.0, 1.0).sqrt() * 255.0) as u8;
        // Open drawer covers home for TalkBack: a COVER mark (home marks
        // painted before it drop out) and where the drawer's own tiles start
        // in this frame's icon list (`a11y_tiles` keeps only those).
        let settled = pos > 0.99;
        let tiles_from = (self.icon_bounds.clone(), self.drawer_tiles_from.clone());
        let sheet = div()
            .id("drawer")
            // motion: static (invisible a11y probes, nothing drawn)
            .when(settled && self.a11y.on(), |d| d
                .child(canvas(|_, _, _| {}, move |_, _, _, _| tiles_from.1.set(Some(tiles_from.0.borrow().len()))).absolute().size_0())
                .children(self.a11y.mark(format!("{}drawer", crate::a11y::COVER), tang_core::a11y::Role::Pane, "App drawer", tang_core::a11y::flag::DISMISSABLE)))
            .absolute()
            .left_0()
            .right_0()
            // The spring may overshoot open by a little; never past the top.
            .top(px((vh * (1.0 - pos)).max(-24.0)))
            .h(px(vh + 24.0))
            // Paper look: the renderer lays the paper (grain, glare, the
            // wallpaper's peek) at 60 % where this sheet's marker is; without
            // it the theme surface at 60 %. Either way home shows through a little.
            .when(!emboss_proto::on(), |d| d.bg(ca(t.surface(), 0x99)))
            .when(emboss_proto::on(), |d| {
                let [h, s, l] = gpui_wgpu::emboss::SHEET_MARK;
                d.child(div().absolute().inset_0().bg(gpui::Hsla { h: 0.0, s: 0.0, l: 0.5, a: 0.004 }).border_1().border_color(gpui::Hsla { h, s, l, a: 0.004 }))
            })
            .when(!emboss_proto::on(), |d| d.child(div().absolute().inset_0().rounded_t(px(24.0)).border_2().border_color(c(t.text()))))
            .rounded_t(px(24.0))
            .occlude()
            .pt(px(top))
            .pl(px(left))
            .pr(px(right))
            .flex()
            .flex_col()
            // Swipe down at the top of the grid (or on the pill) closes.
            .on_scroll_wheel(cx.listener(move |v, e: &ScrollWheelEvent, w, cx| {
                let vh: f32 = w.viewport_size().height.into();
                let at_top = f32::from(v.drawer_scroll.offset().y) >= -0.5;
                let from_rail = v.rail_pass == Some(e.position);
                if from_rail && matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                    v.rail_pass = None;
                }
                if (v.sheet.is_some() || v.sheet_ignore == Some(e.position) || at_top || from_rail) && v.scrub.is_none() && v.sheet_pan(e, vh, false) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                // Drag handle.
                div().absolute().top(px(8.0)).left_0().right_0().flex().justify_center()
                    .child(div().w(px(36.0)).h(px(4.0)).rounded(px(2.0)).bg(c(t.text_dim()))),
            )
            // Slot for the shared search pill, which is drawn above the drawer
            // (render, "search") and rides this slot once the sheet catches it.
            .child(div().id("drawer-pill-slot").flex_none().mt(px(SEARCH_MT)).mb_2().h(px(SEARCH_H)))
            .children(self.drawer_tabs_view(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("drawer-grid")
                            .size_full()
                            .pl_3()
                            .pr(px(RAIL_W))
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .track_scroll(&self.drawer_scroll)
                            .children(rows)
                            .child(div().h(px(48.0 + bottom)).flex_none()),
                    )
                    // A fling scrolls without rebuilding: build again before the spacers show.
                    .child({
                        let (scroll, this) = (self.drawer_scroll.clone(), cx.entity().downgrade());
                        canvas(|_, _, _| {}, move |_, _, _, app| {
                            if built_at.is_some_and(|o| (f32::from(scroll.offset().y) - o).abs() > 0.2 * f32::from(scroll.bounds().size.height)) {
                                let this = this.clone();
                                app.defer(move |app| { let _ = this.update(app, |_, cx| cx.notify()); });
                            }
                        }).absolute().size_0()
                    })
                    // C7 (P9): the empty state crossfades with the grid.
                    .when(self.tog(140, 0, empty) > 0.0, |d| {
                        let lv = self.tog(140, 0, empty).clamp(0.0, 1.0);
                        d.child(
                            div()
                                .absolute()
                                .opacity(lv)
                                .top(px(48.0 + 8.0 * (1.0 - lv)))
                                .left_0()
                                .right_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_3()
                                .text_color(c(t.text()))
                                .child(div().relative().child("Not a damn thang.").children(self.a11y.mark("drawer-nomatch", tang_core::a11y::Role::View, "Not a damn thang. Check T9 mode, or ask the web.", 0)))
                                .child(div().ty(Type::P).text_color(c(t.text_dim())).child("Check T9 mode, or ask the web."))
                                .child(
                                    div()
                                        .id("drawer-web")
                                        .relative()
                                        .children(self.a11y.mark_slop("drawer-web", tang_core::a11y::Role::Button, "Search the web", tang_core::a11y::flag::CLICKABLE, 6.0))
                                        .px_4()
                                        .py_2()
                                        .child(tang_ui::skin::on_surface(tang_ui::skin::Surface::Drawer))
                                        .map(|d| tang_ui::pill_key(d, 18.0, t.accent(), t.bg()))
                                        .child(tang_ui::skin::on_surface(tang_ui::skin::Surface::Paper))
                                        .child("Search the web ↗")
                                        .on_click(cx.listener(move |v, _, _w, cx| {
                                            actions::web_search(&filter_q);
                                            v.blur_field();
                                            cx.notify();
                                        })),
                                ),
                        )
                    })
                    // Smooth bottom fade.
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .flex()
                            .flex_col()
                            .children([0x10u8, 0x30, 0x60, 0x90, 0xc0, 0xe8].map(|a| div().h(px(6.0)).bg(fade(a)))),
                    )
                    // A–Z rail in its own gutter.
                    .when(self.tog(141, 0, self.layout.home.rail) > 0.0, |d| d.child(
                        div()
                            .id("drawer-rail")
                            .absolute()
                            .opacity(self.tog(141, 0, self.layout.home.rail).clamp(0.0, 1.0))
                            .top(px(rail_off))
                            .bottom(px(16.0 + bottom))
                            .right_0()
                            .w(px(RAIL_W))
                            // The rail owns its 48 dp column: taps never reach the
                            // icons (the grid reserves this width, see `pr`). Scroll
                            // still passes, so a sheet pan that slides over the rail
                            // keeps reaching the sheet's handler.
                            .block_mouse_except_scroll()
                            .flex()
                            .flex_col()
                            .ty(Type::Details)
                            // The glass pill behind the letters.
                            .child(glass(div().absolute().top_0().bottom_0().left(px((RAIL_W - 28.0) * 0.5)).w(px(24.0)).rounded(px(12.0)), 0.0, 24.0))
                            // Equal cells (as `rail_letter` divides the rail), each a
                            // TalkBack button spanning the full 48 dp column: its
                            // synthesized tap lands on the cell centre, i.e. that letter.
                            .children(drw::RAIL.iter().map(|l| {
                                // C7 (P10): letters with / without apps tween their ink.
                                let on = self.tog(142, *l as u64, present.contains(l)).clamp(0.0, 1.0);
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(tang_ui::enter::fade(c(t.text()), 0.31 + 0.69 * on))
                                    .child(l.to_string())
                                    .children(self.a11y.mark_reach(
                                        format!("rail/{l}"),
                                        tang_core::a11y::Role::Button,
                                        tang_core::a11y::rail_jump(*l),
                                        tang_core::a11y::flag::CLICKABLE,
                                        0.0,
                                        0.0,
                                    ))
                            }))
                            .on_scroll_wheel(cx.listener(move |v, e: &ScrollWheelEvent, _w, cx| {
                                if v.sheet.is_some() || v.sheet_ignore == Some(e.position) {
                                    // A sheet pan that slid under the rail: not a scrub.
                                    return;
                                }
                                if v.rail_pass == Some(e.position) {
                                    // The drawer's close swipe (L210): let it bubble to the sheet.
                                    return;
                                }
                                cx.stop_propagation();
                                if v.rail_ignore == Some(e.position) {
                                    if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                                        v.rail_ignore = None;
                                    }
                                    return;
                                }
                                let ended = matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
                                let d = e.delta.pixel_delta(px(16.0));
                                let (dx, dy): (f32, f32) = (d.x.into(), d.y.into());
                                let y0: f32 = e.position.y.into();
                                if v.scrub.is_none() {
                                    // Judge a new pan once it has moved RAIL_DECIDE dp:
                                    // fast and mostly downward is the drawer's close
                                    // swipe (L210); anything else scrubs from its start.
                                    let now = Instant::now();
                                    if v.rail_pending.is_some_and(|p| p.0 != e.position) {
                                        v.rail_pending = None;
                                    }
                                    let p = v.rail_pending.get_or_insert((e.position, now, 0.0, 0.0));
                                    p.2 += dx;
                                    p.3 += dy;
                                    let (t0, ax, ay) = (p.1, p.2, p.3);
                                    if !ended && ax.abs().max(ay.abs()) < drw::RAIL_DECIDE {
                                        return;
                                    }
                                    v.rail_pending = None;
                                    if !ended && drw::rail_is_close_swipe(ax, ay, now.duration_since(t0).as_secs_f32()) {
                                        v.rail_pass = Some(e.position);
                                        return;
                                    }
                                    v.scrub = Some(Scrub { start_y: y0, accum: ay - dy, letter: ' ' });
                                }
                                let s = v.scrub.as_mut().expect("scrub set above");
                                // Pans report their start; a scroll *down* of content is a finger moving down.
                                s.accum += dy;
                                let y = s.start_y + s.accum;
                                if !ended && y > v.rail.2 + drw::RAIL_DECIDE * 2.0 && dy > 0.0 {
                                    // Dragged down past the rail's bottom: the drawer closes from here.
                                    v.scrub = None;
                                    v.rail_pass = Some(e.position);
                                    return;
                                }
                                v.rail_scrub(y, &sections_rail, cols_u);
                                if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                                    v.scrub = None;
                                    v.rail_ignore = Some(e.position);
                                }
                                cx.notify();
                            }))
                            .on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, _w, cx| {
                                v.scrub = Some(Scrub { start_y: 0.0, accum: 0.0, letter: ' ' });
                                v.rail_scrub(e.position.y.into(), &sections_tap, cols_u);
                                v.scrub = None;
                                cx.notify();
                            })),
                    ))
                    // Paper look: the bubble's floating glass is drawn here, over
                    // the icons and bumps before it (the renderer copies the frame
                    // at this marker), so it bends them as it moves.
                    .when(emboss_proto::on() && gpui_wgpu::emboss::float_ok() && (self.scrub.is_some() || self.tog(143, 0, scrub_letter.is_some()) > 0.0), |d| {
                        let [h, s, l] = gpui_wgpu::emboss::FLOAT_MARK;
                        d.child(div().absolute().inset_0().bg(gpui::Hsla { h: 0.0, s: 0.0, l: 0.5, a: 0.004 }).border_1().border_color(gpui::Hsla { h, s, l, a: 0.004 }))
                    })
                    // C7 (P3 from the rail): the scrub bubble grows out of the rail and back.
                    .children({
                        let lv = self.tog(143, 0, scrub_letter.is_some());
                        if let Some(l) = scrub_letter { self.scrub_last.set(l) }
                        (lv > 0.0).then(|| self.scrub_last.get()).map(|l| (l, lv))
                    }.map(|(l, lv)| {
                        div()
                            .absolute()
                            .opacity(lv.clamp(0.0, 1.0))
                            .mr(px(-24.0 * (1.0 - lv)))
                            // Beside the finger (left of the rail), centred on it.
                            .right(px(RAIL_W * 0.5 + 24.0))
                            .top(px(((self.scrub.as_ref().map_or(0.0, |s| s.start_y + s.accum)) - rail_top + rail_off - 32.0).max(0.0)))
                            .size(px(64.0))
                            .rounded(px(32.0))
                            .map(|d| glass(d, -32.0, 0.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_family(tang_ui::GLYPH_FAMILY)
                            .text_size(tang_ui::rem(30.0))
                            .text_color(c(t.accent()))
                            .child(l.to_string())
                            // L209: TalkBack follows the scrub letter by letter — the
                            // bubble names the letter under the finger, re-announced
                            // per letter as it crosses them.
                            .children(self.a11y.mark(
                                "rail/scrub-bubble",
                                tang_core::a11y::Role::View,
                                tang_core::a11y::rail_scrub_bubble(l),
                                0,
                            ))
                    })),
            )
            .when(self.tog(145, 0, filtering && match_count > 0) > 0.0, |d| {
                // C7 (P8 badge, P5 count): the match line rises in and its count rolls.
                let lv = self.tog(145, 0, filtering && match_count > 0).clamp(0.0, 1.0);
                if match_count > 0 { self.match_last.set(match_count) }
                let n = self.match_last.get();
                d.child(
                    div().absolute().left_0().right_0().bottom(px(bottom + 8.0 - 8.0 * (1.0 - lv))).opacity(lv).flex().justify_center()
                        .child(div().ty(Type::Details).text_color(c(t.text_dim())).whitespace_nowrap()
                            .child(self.rolled(146, 0, format!("{n} apps left in the gang · Enter opens the first")))),
                )
            });
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("drawer-scrim")
                    .absolute()
                    .inset_0()
                    .bg(ca(t.bg(), scrim))
                    .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                        v.close_drawer();
                        v.blur_field();
                        cx.notify();
                    })),
            )
            .child(sheet)
            .into_any_element()
    }

    /// Dense-grid preview follows the finger between apps; lift opens the
    /// app's popup there. A long-press never launches: lifting early used to
    /// start whatever app sat under the finger.
    fn preview_at(&mut self, p: gpui::Point<gpui::Pixels>, lift: bool, cancel: bool, cx: &mut Context<Self>) {
        if cancel {
            self.preview = None;
            return;
        }
        let under = self.tile_bounds.borrow().iter().rev().find(|(b, _, _)| b.contains(&p)).map(|(_, id, at)| (id.clone(), at.clone()));
        let Some((cur, cur_at, _)) = self.preview.clone() else { return };
        let (now, now_at) = under.unwrap_or((cur.clone(), cur_at.clone()));
        if now != cur || now_at != cur_at {
            self.buzz(actions::Haptic::ClockTick);
            self.preview_since = Instant::now();
        }
        if lift {
            self.preview = None;
            let b = self.tile_bounds.borrow().iter().rev().find(|(_, t, a)| *t == now && *a == now_at).map(|(b, _, _)| *b);
            if let Some(b) = b {
                self.open_menu(now, now_at, b.center().y.into(), cx);
                if let Some(m) = &mut self.menu {
                    m.x = Some(b.center().x.into());
                }
            }
        } else {
            self.preview = Some((now, now_at, p));
        }
    }

    /// Holding still on one app past the long-press timeout turns the
    /// preview into that app's popup (checked every frame while previewing).
    fn preview_hold(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, at, _)) = self.preview.clone() else { return };
        window.request_animation_frame();
        if self.preview_since.elapsed() < Duration::from_millis(self.long_press_ms as u64) {
            return;
        }
        let b = self.tile_bounds.borrow().iter().rev().find(|(_, t, a)| *t == id && *a == at).map(|(b, _, _)| *b);
        self.preview = None;
        if let Some(b) = b {
            self.open_menu(id, at, b.center().y.into(), cx);
            if let Some(m) = &mut self.menu {
                m.x = Some(b.center().x.into());
            }
        }
    }

    fn preview_view(&self, vw: f32) -> Vec<AnyElement> {
        let Some((id, at, p)) = self.preview.as_ref() else { return vec![] };
        let t = self.themes.active();
        let Some(&i) = self.by_id.get(id) else { return vec![] };
        let mut out = vec![];
        if !self.drawer_open() {
            // Soft dim over home so the bubble reads.
            out.push(div().absolute().inset_0().bg(tang_ui::scrim(t.bg(), 0x50)).into_any_element());
        }
        if let Some(b) = self.tile_bounds.borrow().iter().rev().find(|(_, t, a)| t == id && a == at).map(|(b, _, _)| *b) {
            out.push(
                div().absolute().left(b.origin.x).top(b.origin.y).w(b.size.width).h(b.size.height)
                    .rounded(px(12.0)).border_2().border_color(c(t.accent())).into_any_element(),
            );
        }
        let size = 48.0;
        let icon = match self.icons.get(id) {
            Some((_, image)) => img(image.clone()).size(px(size)).into_any_element(),
            None => tang_ui::letter_tile(t, size, &self.apps[i].label).into_any_element(),
        };
        let w = 160.0;
        let fx: f32 = p.x.into();
        // Bubble kept 12 dp inside the screen; the pointer still marks the finger.
        let left = (fx - w / 2.0).clamp(12.0, (vw - 12.0 - w).max(12.0));
        let top = f32::from(p.y) - 144.0;
        let v2 = tang_ui::skin::on();
        let fill = if v2 { ca(t.text(), 0) } else { c(t.text()) };
        out.push(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(w))
                .p_3()
                .rounded(px(20.0))
                .bg(fill)
                .when(v2, |d| d.child(tang_ui::skin::float(20.0)))
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(icon)
                .child(div().ty(Type::P).text_color(c(if v2 { t.text() } else { t.bg() })).child(self.apps[i].label.clone()))
                .into_any_element(),
        );
        out.push(
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    let (x, y): (f32, f32) = (b.origin.x.into(), b.origin.y.into());
                    let mut path = gpui::PathBuilder::fill();
                    path.move_to(gpui::point(px(x), px(y)));
                    path.line_to(gpui::point(px(x + 16.0), px(y)));
                    path.line_to(gpui::point(px(x + 8.0), px(y + 8.0)));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, fill);
                    }
                },
            )
            .absolute()
            .left(px((fx - 8.0).clamp(left + 16.0, left + w - 32.0)))
            .top(px(top + 108.0 - 1.0))
            .w(px(16.0))
            .h(px(8.0))
            .into_any_element(),
        );
        out
    }

    fn app_label(&self, item: &Item) -> String {
        match item {
            Item::App(id) => self.by_id.get(id).map(|&i| self.apps[i].label.clone()).unwrap_or_default(),
            Item::Shortcut(sc) => sc.label.clone(),
            Item::Folder(f) => self.layout.folder(f).map_or_else(|| f.clone(), |x| x.name.clone()),
        }
    }

    /// Drag visuals under the lifted icon: target ring (or dock gap), the
    /// source cell's outline, and a hint pill above the dock with the outcome.
    fn drop_hint(&self, cx: &App) -> Vec<AnyElement> {
        self.ring_drawn.set(false);
        let Some(d) = self.drag.as_ref().filter(|d| d.lifted) else {
            let mut out: Vec<AnyElement> = self.ring_fade_out().into_iter().collect();
            out.extend(self.hint_el(None, cx));
            return out;
        };
        let t = self.themes.active();
        let g = self.geo;
        let full_top = g.dock_top - g.rows as f32 * g.cell_h;
        let ring = |x: f32, y: f32, w: f32, h: f32, col: gpui::Rgba| {
            div().absolute().left(px(x + 2.0)).top(px(y + 2.0)).w(px(w - 4.0)).h(px(h - 4.0)).rounded(px(16.0)).border_2().border_color(col).into_any_element()
        };
        let dock_rect = |i: usize| {
            let ipr = self.layout.ws_dock(self.current_ws()).icons_per_row.max(1) as usize;
            let (r, k) = (i / ipr, i % ipr);
            (g.x0 + k as f32 * g.slot_w, g.dock_bottom - (r as f32 + 1.0) * g.dock_row_h, g.slot_w, g.dock_row_h)
        };
        let name = self.app_label(&d.item);
        let mut out = vec![];
        let pill = |text: String| self.hint_el(Some(text), cx);
        if let Some((target, _)) = self.folder_hover.clone().filter(|(t, _)| self.item_at(t).is_some()) {
            let rect = match target {
                lay::Target::Home(vp) => Some((g.x0 + vp.col as f32 * g.cell_w, full_top + vp.row as f32 * g.cell_h, g.cell_w, g.cell_h)),
                lay::Target::Dock(i) => Some(dock_rect(i)),
                lay::Target::Outside => None,
            };
            let target_name = self.item_at(&target).map(|it| self.app_label(&it)).unwrap_or_default();
            match (self.folder_drop(), rect) {
                (Some((_, Item::Folder(_))), Some((x, y, w, h))) => {
                    out.push(self.target_ring([x, y, w, h], c(t.accent())));
                    out.extend(pill(format!("Pop that thang into {target_name}")));
                }
                (Some(_), Some((x, y, w, h))) => {
                    out.push(self.target_ring([x, y, w, h], c(t.accent())));
                    out.extend(pill(format!("Gang up with {target_name}'s thang.")));
                }
                _ => out.extend(pill(format!("Hang out over {target_name}'s thang to start a gang"))),
            }
            // Source keeps its dim placeholder.
            if let lay::Source::Home(p) = &d.from {
                out.push(ring(g.x0 + p.col as f32 * g.cell_w, full_top + p.row as f32 * g.cell_h, g.cell_w, g.cell_h, ca(t.text_dim(), 0xc0)));
            }
            return out;
        }
        let hint: Option<String> = match self.target_at(d.pos) {
            _ if self.bar_target_at(d.pos, g.x0 * 2.0 + g.cell_w * g.cols as f32).is_some() => None,
            lay::Target::Home(p) => {
                let ws = self.current_ws();
                let mut cells = lay::with_widget_blocks(self.layout.cells(ws), &self.layout.page_widgets(ws), g.cols, None);
                if let lay::Source::Home(from) = &d.from {
                    cells.retain(|c| c.pos() != *from);
                }
                // Where the drop lands: the cell itself when free or once the
                // preview pushed its neighbours aside, else the solver's pick.
                let free = !cells.iter().any(|c| c.pos() == p);
                let spot = if free { Some((p.row, p.col)) } else { lay::reorder_icon(&cells, g.cols, g.rows, p, None).map(|(f, _)| (f.row, f.col)) };
                match spot {
                    Some((r, cc)) => {
                        out.push(self.target_ring([g.x0 + cc as f32 * g.cell_w, full_top + r as f32 * g.cell_h, g.cell_w, g.cell_h], c(t.accent())));
                        Some(format!("{name} lands here"))
                    }
                    None => Some("Home's packed... Dang!".into()),
                }
            }
            lay::Target::Dock(i) => {
                let mut dock = self.layout.ws_dock(self.current_ws()).clone();
                if let lay::Source::Dock(j) = d.from {
                    dock.take(j);
                }
                // A grid row like any other: a free slot takes it, an occupied
                // one pushes aside, and with no room the drop springs back.
                if dock.has_room() || dock.get(i).is_none() {
                    let (x, y, w, h) = dock_rect(i.min(dock.capacity().saturating_sub(1)));
                    out.push(self.target_ring([x, y, w, h], c(t.accent())));
                    Some(format!("Drop that thang, and {name} joins the gang"))
                } else {
                    Some("Dock's full, no room to hang. Dang!".into())
                }
            }
            lay::Target::Outside => None,
        };
        // Source cell: text_dim outline.
        let src_col = ca(t.text_dim(), 0xc0);
        match &d.from {
            lay::Source::Home(p) => out.push(ring(g.x0 + p.col as f32 * g.cell_w, full_top + p.row as f32 * g.cell_h, g.cell_w, g.cell_h, src_col)),
            lay::Source::Dock(i) => {
                let (x, y, w, h) = dock_rect(*i);
                out.push(ring(x, y, w, h, src_col));
            }
            lay::Source::External => {}
        }
        out.extend(self.ring_fade_out());
        out.extend(self.hint_el(hint, cx));
        out
    }

    /// B14 (P8 ring): the drop-target ring springs between cells (LIFT) and
    /// fades its stroke in; when no target remains it fades out where it was.
    fn target_ring(&self, to: [f32; 4], col: gpui::Rgba) -> AnyElement {
        let now = Instant::now();
        let k = self.motion_k_raw();
        let mut st = self.ring_anim.borrow_mut();
        let cur = |st: &Option<([f32; 4], [f32; 4], Instant)>| -> [f32; 4] {
            let Some((a, b, at)) = st else { return to };
            let (e, _) = tang_motion::sampled::since(tang_motion::tokens::LIFT, now.saturating_duration_since(*at).as_secs_f32(), k);
            [a[0] + (b[0] - a[0]) * e, a[1] + (b[1] - a[1]) * e, a[2] + (b[2] - a[2]) * e, a[3] + (b[3] - a[3]) * e]
        };
        match *st {
            Some((_, b, _)) if b == to => {}
            Some(_) => { let c0 = cur(&st); *st = Some((c0, to, now)); }
            None => *st = Some((to, to, now)),
        }
        let r = cur(&st);
        let (_, moving) = tang_motion::sampled::since(tang_motion::tokens::LIFT, now.saturating_duration_since(st.unwrap().2).as_secs_f32(), k);
        if moving {
            self.icons_moving.set(true);
        }
        self.ring_drawn.set(true);
        let a = self.tog(110, 0, true).clamp(0.0, 1.0);
        div().absolute().left(px(r[0] + 2.0)).top(px(r[1] + 2.0)).w(px(r[2] - 4.0)).h(px(r[3] - 4.0)).rounded(px(16.0)).border_2().border_color(tang_ui::enter::fade(col, a)).into_any_element()
    }

    /// B14: the ring left with no target fades out in place.
    fn ring_fade_out(&self) -> Option<AnyElement> {
        if self.ring_drawn.get() {
            return None;
        }
        let a = self.tog(110, 0, false).clamp(0.0, 1.0);
        let last = self.ring_anim.borrow().map(|(_, b, _)| b);
        if a <= 0.0 {
            *self.ring_anim.borrow_mut() = None;
            return None;
        }
        let r = last?;
        let t = self.themes.active();
        Some(div().absolute().left(px(r[0] + 2.0)).top(px(r[1] + 2.0)).w(px(r[2] - 4.0)).h(px(r[3] - 4.0)).rounded(px(16.0)).border_2().border_color(tang_ui::enter::fade(c(t.accent()), a)).into_any_element())
    }

    /// The drag hint capsule above the dock (spec R, `tang_ui::hint`):
    /// `text` while a drag shows one; None once it has none. When the drag
    /// ends the capsule fades (accepted) or shakes then fades (refused: the
    /// last hint said the drop could not land).
    fn hint_el(&self, text: Option<String>, cx: &App) -> Option<AnyElement> {
        let now = std::time::Instant::now();
        let k = self.menu_k(cx);
        let width = |s: &str| {
            let r: f32 = tang_ui::rem_size().into();
            let mut cache = self.hint_w.borrow_mut();
            if let Some(&(_, _, w)) = cache.iter().find(|(t, rr, _)| t == s && *rr == r) {
                return w;
            }
            let w = tang_ui::hint::width_for(tang_ui::measure_cx(cx.text_system(), s, Type::P));
            // Only the current and previous texts matter.
            if cache.len() >= 4 {
                cache.remove(0);
            }
            cache.push((s.to_string(), r, w));
            w
        };
        let mut slot = self.hint_m.borrow_mut();
        let dragging = self.drag.as_ref().is_some_and(|d| d.lifted);
        match (text, slot.as_mut()) {
            (Some(text), Some(m)) if m.dismissed_at.is_none() => {
                if text.as_str() != m.text.as_ref() {
                    let w = m.frame(width(&m.text), now, k).width;
                    m.set_text(text, w, now);
                }
            }
            (Some(text), _) => *slot = Some(tang_ui::HintMotion::new(text, now)),
            (None, Some(m)) if m.dismissed_at.is_none() => {
                if !dragging && m.text.as_ref() == "Home is full" {
                    m.refuse(now);
                } else {
                    m.accept(now);
                }
            }
            (None, _) => {}
        }
        let m = slot.as_ref()?;
        let f = m.frame(width(&m.text), now, k);
        if f.gone {
            *slot = None;
            return None;
        }
        let t = self.themes.active();
        Some(div().absolute().left_0().right_0().top(px(self.geo.dock_top - 40.0)).child(tang_ui::hint(t, m, &f)).into_any_element())
    }

    /// The lifted icon under the finger.
    fn drag_overlay(&self) -> Option<AnyElement> {
        let d = self.drag.as_ref().filter(|d| d.lifted)?;
        let id = match &d.item {
            Item::App(id) => id,
            Item::Shortcut(sc) => &sc.app,
            Item::Folder(_) => return None,
        };
        let size = 64.0;
        let el = match self.icons.get(id) {
            Some((_, image)) => img(image.clone()).size(px(size)).into_any_element(),
            None => {
                let label = self.by_id.get(id).map(|&i| self.apps[i].label.clone()).unwrap_or_default();
                tang_ui::letter_tile(self.themes.active(), size, &label).into_any_element()
            }
        };
        Some(
            div()
                .absolute()
                .left(d.pos.x - px(size / 2.0))
                .top(d.pos.y - px(size * 0.9))
                .size(px(size))
                .rounded(px(size * 0.3))
                .shadow(vec![
                    // Soft ground shadow, then the accent hard shadow.
                    gpui::BoxShadow { color: gpui::hsla(0.0, 0.0, 0.0, 0.35), offset: gpui::point(px(0.0), px(12.0)), blur_radius: px(16.0), spread_radius: px(-4.0), inset: false },
                    gpui::BoxShadow { color: c(self.themes.active().accent()).into(), offset: gpui::point(px(4.0), px(4.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: false },
                ])
                .child(el)
                .into_any_element(),
        )
    }

    fn hits(&self) -> Vec<AnyHit> {
        if self.search.text().trim().is_empty() {
            return vec![];
        }
        let q = self.search.text();
        let fresh = || {
            let index = self.find.index.get_or_init(|| tang_core::search::Index::new(&self.apps, &self.config.search));
            let mut h = tang_core::settings::search_all_in(index, &self.apps, q, &self.state.usage, now(), &self.config.search, self.profile_facts);
            h.truncate(self.config.search.max_results);
            h
        };
        // Once per text, not per frame. (Usage fades with time: good for a minute.)
        let minute = now() / 60;
        let mut kept = self.find.hits.borrow_mut();
        kept.retain(|k| k.0 == minute);
        if let Some(k) = kept.iter().find(|k| k.1 == q) {
            // Test builds: search anyway and compare.
            static CHECK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *CHECK.get_or_init(|| cfg!(not(target_os = "android")) && std::env::var_os("TANG_KEEP_CHECK").is_some()) {
                let mut now_h = search_all_with(&self.apps, q, &self.state.usage, now(), &self.config.search, self.profile_facts);
                now_h.truncate(self.config.search.max_results);
                let ids = |h: &[AnyHit]| h.iter().map(|h| self.hit_key(h)).collect::<Vec<_>>();
                if ids(&now_h) == ids(&k.2) { log::info!("find-check: same ({})", k.2.len()) } else { log::error!("find-check: STALE results for {q:?}") }
            }
            return k.2.clone();
        }
        let h = fresh();
        if kept.len() >= 4 { kept.remove(0); }
        kept.push((minute, q.to_string(), h.clone()));
        h
    }

    /// The apps, their usage, the profiles or the search settings changed.
    fn find_changed(&mut self) {
        self.find = FindMemo { rev: self.find.rev.wrapping_add(1), ..Default::default() };
    }

    /// Search pill state (spec 3.7 D). Loading/Error only matter while there
    /// is nothing to search yet (a cached listing keeps search live).
    /// Disabled: search is configured off (`search.max_results = 0` returns
    /// nothing, so the pill is inert). Read-only is never used on the live
    /// home: no app surface draws a non-interactive pill (the preview crate
    /// shows it).
    fn pill_state(&self) -> tang_ui::PillState {
        let empty = self.raw.is_empty();
        // max_results caps home hits only; the drawer filter ignores it.
        let disabled = self.config.search.max_results == 0 && !self.drawer_open();
        tang_ui::PillState::resolve(false, disabled, self.list_error && empty, self.listing && empty)
    }

    /// Keyboard for the focused field, else the search pill.
    fn show_keyboard(&mut self) {
        let f = self.focused.unwrap_or(FocusedField::Search);
        self.focus_field(f);
    }

    /// Switch text keyboard <-> phone keypad; remembered in state.toml.
    fn toggle_keyboard(&mut self, cx: &mut Context<Self>) {
        self.kb_mode = self.kb_mode.toggled();
        self.pill.mode_seq += 1;
        self.state.keyboard = Some(self.kb_mode);
        self.save_state(cx);
        self.show_keyboard();
    }

    /// Start the close animation. Returns whether a menu was open.
    fn close_menu(&mut self) -> bool {
        match &mut self.menu {
            Some(m) if m.closing.is_none() => {
                m.closing = Some(Instant::now());
                true
            }
            _ => false,
        }
    }

    /// Fallback release of a held overscroll for platforms that never send an
    /// Ended phase: only after a long quiet spell, so a finger held still past
    /// the end keeps the band (release is on TouchPhase::Ended). Called each frame.
    fn menu_overscroll_tick(&mut self) {
        if let Some(m) = self.menu.as_mut() {
            if m.overscroll != 0.0 && m.over_last.is_some_and(|t| t.elapsed() > Duration::from_millis(600)) {
                m.over_release = Some((popup::overscroll_offset(m.overscroll), Instant::now()));
                m.overscroll = 0.0;
            }
        }
    }

    /// Animator scale for the menu's motion: 0 under reduce motion (spec Q).
    fn menu_k(&self, cx: &App) -> f32 {
        self.motion_k(cx)
    }

    /// Motion scale for every spring and one-shot (motion-polish item 0):
    /// Android's animator duration scale, 0 under reduce motion.
    /// [`motion_k`](Self::motion_k) without a context.
    fn motion_k_raw(&self) -> f32 {
        motion_k(self.anim_scale, tang_ui::pill::reduce_motion())
    }

    fn motion_k(&self, _cx: &App) -> f32 {
        motion_k(self.anim_scale, tang_ui::pill::reduce_motion())
    }

    /// The user asked for less motion: optional flourishes (the welcome-back
    /// rise) are skipped; everything else plays shortened via [`motion_k`].
    fn motion_reduced(&self, _cx: &App) -> bool {
        tang_motion::MotionEnv::new(tang_ui::pill::reduce_motion(), self.anim_scale).reduced()
    }

    fn menu_open(&self) -> bool {
        self.menu.as_ref().is_some_and(|m| m.closing.is_none())
    }

    fn open_menu(&mut self, id: AppId, from: lay::Instance, y: f32, cx: &mut Context<Self>) {
        let Some(&i) = self.by_id.get(&id) else { return };
        // Feedback first: the binder calls below can be slow when system_server is busy.
        self.buzz(actions::Haptic::LongPress);
        let raw = self.raw[i].clone();
        let mut shortcuts = actions::shortcuts(&raw);
        shortcuts.truncate(tang_core::menu::MAX_SHORTCUTS);
        let facts = MenuFacts {
            system: raw.flags & tang_android_bridge::raw::FLAG_SYSTEM != 0,
            updated: raw.flags & tang_android_bridge::raw::FLAG_UPDATED_SYSTEM != 0,
            can_uninstall: actions::can_uninstall(&raw),
            shortcuts: shortcuts.len(),
            can_pause: actions::can_pause_app(&raw.pkg),
        };
        log::info!("menu {}: {facts:?}", id.0);
        let opened = Instant::now();
        let icons = vec![None; shortcuts.len()];
        if !shortcuts.is_empty() {
            // Shortcut icons (several IPCs + bitmap draws each) load off the UI thread.
            let icon_px = (popup::SHORTCUT_ICON * self.icon_px as f32 / ICON).round().max(1.0) as u32;
            let ids: Vec<String> = shortcuts.iter().map(|s| s.id.clone()).collect();
            let task = cx.background_executor().spawn(async move {
                ids.iter().map(|s| actions::shortcut_icon(&raw, s, icon_px)).collect::<Vec<_>>()
            });
            let menu_id = id.clone();
            cx.spawn(async move |this, cx| {
                let loaded = task.await;
                let _ = this.update(cx, |v, cx| {
                    let Some(m) = v.menu.as_mut().filter(|m| m.id == menu_id && m.opened == opened) else { return };
                    m.icons = loaded.into_iter().map(|i| i.and_then(to_render_image)).collect();
                    cx.notify();
                });
            })
            .detach();
        }
        let raw_pkg = self.raw[i].pkg.clone();
        let mut items = menu_items(facts);
        // Pin rows go right after Open / shortcuts.
        let at = items.iter().take_while(|i| i.is_row()).count();
        let mut pins = vec![];
        // Remove takes only the pressed copy; the drawer / search popup has none (Launcher3).
        if self.layout.holds_instance(self.current_ws(), &id, &from) {
            pins.push(MenuItem::Unpin);
        }
        if !self.layout.on_home(&id) {
            pins.push(MenuItem::AddHome);
        }
        if !self.layout.in_dock(self.current_ws(), &id) && self.layout.ws_dock(self.current_ws()).has_room() {
            pins.push(MenuItem::AddDock);
        }
        if tang_android_bridge::widgets::providers().iter().any(|p| p.package == raw_pkg) {
            pins.push(MenuItem::Widgets);
        }
        items.splice(at..at, pins);
        let hide_blocked = self.hide_blocked(&id);
        self.menu = Some(Menu { id, from, y, x: None, items, shortcuts, icons, opened, layout: None, closing: None, perms_tab: false, scroll: ScrollHandle::new(), btn_down: None, btn_released: None, close_tap: false, tab_from: 0.0, tab_retap: false, tab_changed_at: None, held: None, dropped: Default::default(), overscroll: 0.0, over_last: None, over_release: None, reject_at: None, hide_blocked, card: Default::default() });
    }

    /// Hide would fail (config.toml unreadable, unparsable or unsafe to edit):
    /// the menu shows it disabled and shakes on a tap (spec Q).
    fn hide_blocked(&self, id: &AppId) -> bool {
        let text = match std::fs::read_to_string(&self.paths.config) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(_) => return true,
        };
        tang_core::menu::add_hidden(&text, &id.0).is_err()
    }

    /// Add the app to `search.hidden`, editing config.toml in place.
    fn hide_app(&mut self, id: &AppId) {
        let path = self.paths.config.clone();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                log::error!("hide {}: read config.toml: {e}", id.0);
                return actions::toast("Couldn't hide that thang. config.toml won't open.");
            }
        };
        match tang_core::menu::add_hidden(&text, &id.0) {
            Ok(Some(new)) => {
                let tmp = tang_core::config_tmp(&path);
                let r = std::fs::write(&tmp, new).and_then(|_| std::fs::rename(&tmp, &path));
                if let Err(e) = r {
                    let _ = std::fs::remove_file(&tmp);
                    log::error!("hide {}: write config.toml: {e}", id.0);
                    return actions::toast("Couldn't hide that thang. config.toml won't save. Dang!");
                }
                log::info!("hidden from search: {}", id.0);
                self.reload_config_if_changed();
            }
            Ok(None) => {}
            Err(e) => {
                log::error!("hide {}: {e}", id.0);
                actions::toast(match e {
                    tang_core::menu::HideError::Parse(_) => "Couldn't hide: fix the error in config.toml first",
                    tang_core::menu::HideError::Unsafe => "Couldn't hide that thang. Add it to search.hidden in config.toml by hand.",
                });
            }
        }
    }

    /// A touch on the empty space above the results: clear the pill and go home.
    fn dismiss_search(&mut self) {
        self.search.set_text("");
        self.close_menu();
        self.blur_field();
        if self.config.search_on_home {
            self.sf_dismissed = true;
        }
    }

    /// End a wordmark edit: drop the caret, keep the text (an empty one
    /// falls back to "Tang"), hide the keyboard.
    /// A tap on the pill while a widget is in edit / drag ends edit mode
    /// (Launcher3: tapping outside ends resize) instead of opening the keyboard.
    fn pill_blocked_by_widget(&mut self) -> bool {
        if self.widget_edit.is_some() || self.wdrag.is_some() || self.pending_widget.is_some() {
            if self.wdrag.is_none() {
                self.widget_edit = None;
            }
            return true;
        }
        false
    }

    fn finish_wordmark_edit(&mut self) {
        if self.editing_wordmark {
            self.editing_wordmark = false;
            self.layout.wordmark_text = self.wordmark_field.text().trim().to_string();
            self.layout_dirty = true;
        }
        self.blur_field();
    }

    /// Flush look edits now (state is otherwise only saved on Pause).
    pub(super) fn save_if_dirty(&mut self, cx: &mut Context<Self>) {
        if self.state_dirty {
            self.save_state(cx);
        }
    }

    fn save_state(&mut self, cx: &mut Context<Self>) {
        self.state_dirty = false;
        let state = self.state.clone();
        let path = self.paths.state.clone();
        let (w, gen) = (self.state_writer.clone(), self.state_writer.ticket());
        cx.background_executor().spawn(async move { w.write(gen, "state.toml", || state.save(&path)) }).detach();
    }

    /// Launch by id (never by a row index captured before a relist), with the
    /// row's centre `y_logical` as the animation source.
    fn launch_id(&mut self, id: &AppId, y_logical: f32, scale: f32, width: f32, cx: &mut Context<Self>) {
        let Some(&i) = self.by_id.get(id) else {
            log::info!("launch {}: no longer listed", id.0);
            return;
        };
        let raw = self.raw[i].clone();
        // Paused / stopped profile: launching would fail. Every launch path
        // (results, home, dock, drawer) comes through here, so ask the system
        // to turn the profile back on instead; the app list refreshes when the
        // profile becomes available.
        // Listed as paused, or the profile stopped since the last listing
        // (live check; no broadcast covers that case).
        let live_paused = !raw.primary && !actions::profile_available(raw.serial);
        if live_paused && raw.flags & tang_android_bridge::raw::FLAG_QUIET == 0 {
            self.apps_dirty = true;
            self.relist(cx);
        }
        if live_paused || raw.flags & tang_android_bridge::raw::FLAG_QUIET != 0 {
            let ok = actions::unpause_profile(raw.serial);
            log::info!("launch {}: profile paused, requested unpause (accepted={ok})", id.0);
            self.menu = None;
            cx.notify();
            return;
        }
        // The icon square where the launch press lands, else the row (I).
        let icons: Vec<[f32; 4]> = self.icon_anchor.iter().chain(&self.row_icon_anchor)
            .filter(|(_, a)| a == id)
            .map(|(b, _)| [b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into()])
            .collect();
        let bounds = lay::launch_bounds(&icons, y_logical, row_h(), width, scale);
        if actions::launch(&raw, bounds) {
            log::info!("launch {}", id.0);
            let from_folder = self.folder_open.clone().filter(|f| self.layout.folder(f).is_some_and(|x| x.apps.contains(id)));
            // Launch from the card: it closes (the app covers it), so the
            // welcome gate sees no folder when we come back.
            if from_folder.is_some() {
                self.close_folder();
            }
            self.soak_note("launch", |s, d| s.launched(d), cx);
            if let Some(f) = from_folder {
                self.soak_note("folder-launch", |s, d| s.folder_used(d, &f), cx);
            }
            self.state.usage.record(id, now());
            self.find.hits.borrow_mut().clear();
            self.save_state(cx);
            self.icon_moments.entry(id.clone()).or_default().launch = Some(Instant::now());
            // Welcome back: pose the rows now, hidden under the app.
            if !self.motion_reduced(cx) {
                self.welcome = Welcome { launched: Some((id.clone(), Instant::now())), posed: true, ..Default::default() };
            }
            // The results card sinks once the icon's launch press has landed.
            self.results_motion.launched(Instant::now());
            self.search.set_text("");
            self.pill.launch_seq += 1;
            self.menu = None;
            self.blur_field();
            if self.drawer_open() {
                self.drawer = Spring::new(0.0, 0.0, 0.0);
                self.search.set_text("");
            }
        } else {
            log::warn!("launch {} failed", id.0);
        }
    }

    /// Centre y (logical px) of the best hit's row, which sits directly above
    /// the search box (see `render`'s layout).
    fn first_row_y(&self, window: &Window) -> f32 {
        let vh: f32 = window.viewport_size().height.into();
        let bottom = self.bottom_inset(window.scale_factor());
        vh - bottom - SEARCH_MB - SEARCH_H - SEARCH_MT - PANEL_PY - row_h() / 2.0
    }

    fn bottom_inset(&self, scale: f32) -> f32 {
        let [_, mut bottom, _, _, ime] = self.insets.map(|v| v / scale);
        if self.insets[0] == 0.0 && bottom == 0.0 {
            if let Some(w) = gpui_mobile::android::jni::platform().and_then(|p| p.primary_window()) {
                bottom = w.safe_area_insets_logical().bottom;
            }
        }
        bottom.max(ime)
    }

    /// The search text changed: menu, key pulse, miss shake, scroll reset.
    fn search_changed(&mut self, _window: &Window) {
        let q = self.search.text().to_string();
        let before = std::mem::replace(&mut self.search_before, q.clone());
        if q != before { tang_android_bridge::keytrace::mark("query", format_args!("{q:?}")); }
        if self.drawer_open() {
            if q != before {
                self.pill.key_seq += 1;
                // Shake once, on the key that leaves the drawer empty.
                if !q.is_empty() && self.drawer_entries().is_empty() {
                    let cfg = &self.config.search;
                    if before.is_empty() || !drw::entries(&self.apps, &before, cfg.t9, |a| cfg.is_hidden(&a.id)).is_empty() {
                        if self.pill_state().may_miss() { self.pill.miss_seq += 1; }
                    }
                }
            }
            self.drawer_scroll.set_offset(gpui::Point::default());
            return;
        }
        self.close_menu();
        if q != before && !q.is_empty() {
            self.pill.key_seq += 1;
            // Shake once, on the key that leaves nothing to show.
            if self.hits().is_empty() {
                let had = before.is_empty() || {
                    let now_q = std::mem::replace(&mut self.search, text_input::single(&before, text_input::cap::SEARCH));
                    let had = !self.hits().is_empty();
                    self.search = now_q;
                    had
                };
                if had {
                    if self.pill_state().may_miss() { self.pill.miss_seq += 1; }
                }
            }
        } else if q != before {
            self.pill.key_seq += 1;
        }
    }

    /// Enter in the search pill: launch / run the first entry.
    fn search_submit(&mut self, window: &Window, cx: &mut Context<Self>) {
        let scale = window.scale_factor();
        let width: f32 = window.viewport_size().width.into();
        let q = self.search.text().to_string();
        if self.drawer_open() {
            if !q.is_empty() && self.drawer_entries().is_empty() {
                if self.pill_state().may_miss() { self.pill.miss_seq += 1; }
            }
            if let Some(&i) = self.drawer_entries().first() {
                let id = self.apps[i].id.clone();
                let y = self.first_row_y(window);
                self.launch_id(&id, y, scale, width, cx);
            }
            return;
        }
        if self.palette_text().is_some() {
            match self.palette_rows().into_iter().find_map(|r| r.action) {
                Some(a) => self.run_palette(a, cx),
                None => self.pill.miss_seq += 1,
            }
            return;
        }
        if !q.is_empty() && self.hits().is_empty() {
            if self.pill_state().may_miss() { self.pill.miss_seq += 1; }
        }
        let first = self.hits().first().cloned();
        // The Tang "Call recordings" entry opens like a tap (rec_view.rs).
        if tang_core::recordings::entry_on_enter(&q, first.is_some()) {
            self.search.set_text("");
            self.rec_open(cx);
            cx.notify();
            return;
        }
        match first.as_ref() {
            Some(AnyHit::App(h)) => {
                let id = self.apps[h.index].id.clone();
                let y = self.first_row_y(window);
                self.launch_id(&id, y, scale, width, cx);
            }
            Some(AnyHit::Setting(h)) => {
                let id = settings_catalog().entries[h.index].id.clone();
                self.launch_setting(&id);
            }
            Some(AnyHit::Action(h)) => self.run_profile_action(h.action),
            None => {}
        }
    }

    /// Weather Location row: edit the city.
    fn weather_focus(&mut self) {
        if let Some(ws) = self.weather_sheet.as_mut() {
            ws.editing = true;
            ws.query = text_input::single("", text_input::cap::WEATHER);
            ws.status = None;
        }
        self.focus_field(FocusedField::WeatherLocation);
    }

    fn weather_submit(&mut self, cx: &mut Context<Self>) {
        let Some(ws) = self.weather_sheet.as_mut() else { return };
        ws.editing = false;
        let q = ws.query.text().trim().to_string();
        if !q.is_empty() {
            ws.status = Some("Looking up…");
        }
        self.blur_field();
        if !q.is_empty() {
            self.geocode(q, cx);
        }
    }

    /// A toggle (tang_ui::menu::toggle_ex) whose flip plays whenever `on`
    /// changes, synchronous or not (a permission granted on return from its
    /// system page flips when the state arrives).
    fn toggle_view(&self, key: &str, on: bool) -> AnyElement {
        let now = Instant::now();
        let mut map = self.toggle_anim.borrow_mut();
        let e = map.entry(key.to_string()).or_insert((on, now - Duration::from_secs(10), if on { 1.0 } else { 0.0 }));
        if e.0 != on {
            *e = (on, now, if on { 0.0 } else { 1.0 });
        }
        let m = tang_ui::menu::ToggleMotion { on, from_p: e.2, changed_at: Some(e.1), ..Default::default() };
        let (el, moving) = tang_ui::menu::toggle_ex(self.themes.active(), SharedString::from(format!("tg-{key}")), m, motion_k(self.anim_scale, tang_ui::pill::reduce_motion()));
        if moving {
            self.icons_moving.set(true);
        }
        el
    }

    /// Search-first "Frequent" row: one card, top 5 apps by frecency, icons only.
    fn frequent_ids(&self) -> Vec<AppId> {
        let ids: Vec<&AppId> = self.apps.iter().filter(|a| !self.config.search.is_hidden(&a.id)).map(|a| &a.id).collect();
        self.state.usage.top(ids, 5, now())
    }

    fn frequent_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active();
        // C5 (P8 rise + P4 stagger, P6 icons): the card rises on its own
        // presence; icons pop in staggered and fade in over their letter face.
        let card = self.frequent_lv.get();
        let icons = self.frequent_ids().into_iter().enumerate().map(|(i, id)| {
            let key = id.clone();
            let start = self.frequent_at.get() + Duration::from_millis(tang_motion::Stagger::ENTER.delay_ms(i));
            let (lv, mv) = self.toggles.appear_from(&(131, tkey((&id, self.frequent_epoch.get()))), start, Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
            let lv = if mv { lv } else { 1.0 };
            if mv {
                self.icons_moving.set(true);
            }
            let label = self.by_id.get(&id).map(|&k| self.apps[k].label.clone()).unwrap_or_default();
            div()
                .id(SharedString::from(format!("freq-{}", id.0)))
                .size(px(48.0))
                .flex()
                .items_center()
                .justify_center()
                .opacity(lv.clamp(0.0, 1.0))
                .child(div().size(px(40.0 * (0.6 + 0.4 * lv))).child(self.icon_face(&id, 40.0 * (0.6 + 0.4 * lv), &label)))
                .on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, _w, cx| {
                    launch_from(v, &key, e.position, cx);
                    cx.notify();
                }))
        });
        tang_ui::card(t)
            .mx_3()
            .mb_1()
            .p_2()
            .relative()
            .top(px(8.0 * (1.0 - card)))
            .opacity(card.clamp(0.0, 1.0))
            .flex()
            .flex_col()
            .gap_1()
            .child(div().px_1().ty(Type::Label).text_color(c(t.text_dim())).child("FREQUENT"))
            .child(div().flex().justify_around().children(icons))
            .into_any_element()
    }

    fn request_visible_icons(&mut self, hits: &[AnyHit]) {
        if self.icon_px == 0 || self.last_icon_query.as_deref() == Some(self.search.text()) {
            return;
        }
        self.last_icon_query = Some(self.search.text().to_string());
        let keys: Vec<IconKey> = hits
            .iter()
            .filter_map(|h| match h {
                AnyHit::App(h) => Some(h),
                AnyHit::Setting(_) | AnyHit::Action(_) => None,
            })
            .filter(|h| !self.icons.contains_key(&self.apps[h.index].id))
            .map(|h| IconKey::new(&self.raw[h.index], self.icon_px))
            .collect();
        if !keys.is_empty() {
            self.worker.request(keys, true);
        }
    }

    /// A result row's stable key for results motion (app id / setting id / action).
    fn hit_key(&self, h: &AnyHit) -> String {
        match h {
            AnyHit::App(h) => self.apps.get(h.index).map_or_else(String::new, |a| a.id.0.clone()),
            AnyHit::Setting(h) => format!("setting:{}", settings_catalog().entries.get(h.index).map_or("", |e| e.id.as_str())),
            AnyHit::Action(h) => format!("action:{:?}", h.action),
        }
    }

    /// `row_w`: the card's inner width (rows fill it).
    fn row(&self, hit: &Hit, row_w: f32, (st, sb): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let i = hit.index;
        let app = &self.apps[i];
        let pressed = self.menu.as_ref().is_some_and(|m| m.id == app.id);
        // Fit by measured widths: reason drops first, then tags whole, then the name ellipsizes.
        let tags: Vec<&'static str> = [(app.work, "work"), (app.private, "private"), (app.paused, "paused"), (app.play_missing(), "needs Play")]
            .into_iter()
            .filter_map(|(on, s)| on.then_some(s))
            .collect();
        let reason = hit
            .reason
            .as_ref()
            .filter(|k| self.config.search.shows_reason(k))
            // The profile is already shown as a tag; don't repeat it as the reason.
            .filter(|k| k.source != tang_core::Source::Profile)
            .map(|k| format!("· {}", k.text))
            // Apps inside a folder say so when nothing else explains the hit.
            // motion: static (a string value, not a mount)
            .or_else(|| hit.reason.is_none().then(|| self.layout.folder_of(&app.id)).flatten().map(|f| format!("· in {}", f.name)));
        let avail = tang_ui::results::name_room(row_w, tang_ui::results::icon_size(), app.offline());
        let name_w = text_w(window, &app.label, Type::H4);
        let tag_ws: Vec<f32> = tags.iter().map(|s| tag_w(window, s)).collect();
        let reason_w = reason.as_deref().map_or(0.0, |r| text_w(window, r, Type::P));
        // Reason drops whole first, then tags (rightmost first), then the name ellipsizes.
        let fit = tang_ui::results::fit(avail, name_w, 0.0, &tag_ws, reason_w);
        let (show_reason, kept) = (fit.reason, fit.tags);
        let label: SharedString = app.label.clone().into();
        // Pressed: the band is `muted` (exempt from the AA checks), so the
        // matched letters go to `text` there (F).
        let hl = if pressed { t.text() } else { t.highlight() };
        let highlights = label
            .char_indices()
            .enumerate()
            .filter(|(ci, _)| hit.indices.contains(&(*ci as u32)))
            .map(|(_, (b, ch))| (b..b + ch.len_utf8(), HighlightStyle { color: Some(c(hl).into()), ..Default::default() }))
            .collect::<Vec<_>>();
        // Icon: rem(24), the name's line box (M).
        let ri = tang_ui::results::icon_size();
        // An App icon sticker, as home tiles (N): pressed while a finger is
        // down, lifted while its menu is open, launch / best-hit settle moments.
        let face = self.icon_face(&app.id, ri, &app.label);
        // Painted position (pressed while the finger is down): the launch source (I).
        let painted = (self.row_icons.clone(), app.id.clone());
        let face = div().relative().size(px(ri)).child(face)
            .child(canvas(|_, _, _| {}, move |b, _, window, _| {
                painted.0.borrow_mut().push((b.intersect(&window.content_mask().bounds), painted.1.clone()))
            }).absolute().inset_0())
            .into_any_element();
        let lifted = self.menu.as_ref().is_some_and(|m| m.id == app.id && m.closing.is_none());
        let motion = tang_ui::IconMotion {
            pressed: !lifted && self.press.as_ref().is_some_and(|(pid, _, _)| pid == &app.id),
            lifted,
            launch_at: self.icon_moments.get(&app.id).and_then(|m| m.launch),
            settle_at: self.results_motion.row(&app.id.0, Instant::now()).settle_at,
            ..Default::default()
        };
        let (icon, moving) = tang_ui::animated_icon_ex(t, SharedString::from(format!("result-{}", app.id.0)), motion, ri, face, tang_ui::pill::reduce_motion());
        if moving {
            self.icons_moving.set(true);
        }
        // Touch long press is a GPUI gesture (LongPressEvent), not a timed
        // mouse press: listen for it over this row's visible bounds and claim it.
        let entity = cx.entity().downgrade();
        let lp_id = app.id.clone();
        // motion: static (press feedback is direct input: immediate)
        let press_bg = pressed.then(|| c(popup::muted(t)));
        let long_press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _cx| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                // Pressed highlight: only its visible part, rounded on every
                // side, so a row scrolled under the card's curved corner never
                // pokes past it (GPUI clips to rectangles).
                // Band inset 4 dp left/right and 2 dp top/bottom, radius 12 (M).
                if let Some(bg) = press_bg {
                    use tang_ui::results::metrics::{PRESS_RADIUS, PRESS_X, PRESS_Y};
                    let band = gpui::Bounds::from_corners(
                        // The row's hitbox carries end slop; the band stays on the visual row.
                        bounds.origin + gpui::point(px(PRESS_X), px(st + PRESS_Y)),
                        bounds.bottom_right() - gpui::point(px(PRESS_X), px(sb + PRESS_Y)),
                    )
                    .intersect(&window.content_mask().bounds);
                    if band.size.height > px(0.0) {
                        window.paint_quad(gpui::fill(band, bg).corner_radii(px(PRESS_RADIUS)));
                    }
                }
                let (entity, id) = (entity.clone(), lp_id.clone());
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let opened = entity.update(cx, |v, cx| {
                        if v.menu_open() || v.rec.open {
                            return false;
                        }
                        v.press = None;
                        if v.drag.is_none() {
                            v.drag = Some(Drag { item: Item::App(id.clone()), from: lay::Source::External, start: e.position, pos: e.position, lifted: false, lifted_at: None });
                        }
                        v.open_menu(id.clone(), lay::Instance::None, bounds.center().y.into(), cx);
                        cx.notify();
                        true
                    });
                    if opened {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .id(("row", i))
            .relative()
            // Never shrink: a long list scrolls (result-rows) instead of squeezing rows.
            .flex_none()
            // Hit = the 40 dp pitch, split at the divider; list ends add slop.
            .h(px(row_h() + st + sb))
            .mt(px(-st)).mb(px(-sb))
            .block_mouse_except_scroll()
            .child(long_press)
            .pl(px(tang_ui::results::metrics::INSET)).pr(px(tang_ui::results::metrics::INSET))
            .flex()
            .items_center()
            .gap(px(tang_ui::results::metrics::GAP))
            .ty(Type::H4)
            .child(icon)
            .child(name_el(fit.name_whole, c(t.text())).child(StyledText::new(label).with_highlights(highlights)))
            .opacity(1.0 - 0.5 * self.tog(122, tkey(&app.id), app.paused).clamp(0.0, 1.0))
            // Tags (work / private / paused / needs Play) drop whole, never clipped.
            .children(tags.into_iter().take(kept).map(|s| tang_ui::tag(t, s).flex_none()))
            .children(reason.filter(|_| show_reason).map(|r| {
                // Shown only when it fits whole: never ellipsized.
                div().flex_none().whitespace_nowrap().ty(Type::P).text_color(c(t.text_dim())).child(r)
            }))
            // No Network: wifi-off at the right edge; its space is kept, the reason shrinks first.
            // motion: static (per-app glyph, fixed for the row's life; rows animate via results_motion)
            .children(app.offline().then(|| div().flex_none().ml_auto().size(px(16.0)).child(popup::glyph_at(popup::Glyph::WifiOff, c(t.text_dim()), 16.0))))
            .on_mouse_down(MouseButton::Left, cx.listener({
                let id = app.id.clone();
                move |v, e: &MouseDownEvent, _w, _cx| {
                    // Touch taps arrive as a synthesized down/up on release;
                    // a held mouse (desktop) still opens the menu on release.
                    v.press = Some((id.clone(), Instant::now(), e.position.y.into()));
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener({
                let id = app.id.clone();
                move |v, e: &MouseUpEvent, w, cx| {
                    let Some((pid, at, y)) = v.press.take() else { return };
                    if pid != id {
                        return;
                    }
                    if at.elapsed() >= LONG_PRESS {
                        v.open_menu(id.clone(), lay::Instance::None, y, cx);
                    } else {
                        let scale = w.scale_factor();
                        let width: f32 = w.viewport_size().width.into();
                        v.launch_id(&id, e.position.y.into(), scale, width, cx);
                    }
                    cx.notify();
                }
            }))
    }

    /// Open a catalog setting (with its fallback chain) and reset like an app launch.
    fn launch_setting(&mut self, id: &str) {
        match actions::launch_setting(id) {
            Some(opened) => {
                log::info!("launch setting {id} -> {opened}");
                self.search.set_text("");
                self.menu = None;
                self.press = None;
                self.blur_field();
            }
            None => log::warn!("launch setting {id} failed"),
        }
    }

    /// Lock / unlock Private Space (quiet mode, allowed for the default
    /// launcher) or End session. No unprivileged logout API exists
    /// (`DevicePolicyManager.logoutUser` needs a device owner), so End session
    /// opens Settings → Multiple users, where the user switches / removes.
    fn run_profile_action(&mut self, a: ProfileAction) {
        match a {
            ProfileAction::LockPrivate | ProfileAction::UnlockPrivate => {
                let lock = a == ProfileAction::LockPrivate;
                let ok = actions::set_private_locked(lock);
                log::info!("private space lock={lock}: accepted={ok}");
                if ok && lock {
                    // Hide right away; the profile broadcast relists for real. An
                    // unlock waits for the credential prompt: PROFILE_AVAILABLE relists.
                    self.profile_facts.private = Some(lock);
                    for app in self.apps.iter_mut().filter(|a| a.private) {
                        app.paused = lock;
                    }
                    self.find_changed();
                    self.apps_dirty = true;
                }
                self.search.set_text("");
                self.menu = None;
                self.press = None;
                self.blur_field();
            }
            ProfileAction::EndSession => {
                log::info!("end session: no unprivileged logout API; opening user settings");
                self.launch_setting("users");
            }
        }
    }

    /// A profile action result: lock glyph-free tile with the action's
    /// initial, title, and a "Settings ›" breadcrumb for End session.
    fn action_row(&self, hit: &ActionHit, row_w: f32, (st, sb): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let action = hit.action;
        let label: SharedString = action.title().into();
        // The breadcrumb is the secondary text: it drops before the title ellipsizes.
        let crumb = (action == ProfileAction::EndSession).then_some("Users ›");
        let avail = tang_ui::results::name_room(row_w, tang_ui::results::icon_size(), false);
        let name_w = text_w(window, &label, Type::H4);
        let crumb_w = crumb.map_or(0.0, |s| text_w(window, s, Type::P));
        let fit = tang_ui::results::fit(avail, name_w, crumb_w, &[], 0.0);
        let show_crumb = fit.lead;
        let highlights = label
            .char_indices()
            .enumerate()
            .filter(|(ci, _)| hit.indices.contains(&(*ci as u32)))
            .map(|(_, (b, ch))| (b..b + ch.len_utf8(), HighlightStyle { color: Some(c(t.highlight()).into()), ..Default::default() }))
            .collect::<Vec<_>>();
        let tile = div()
            .size(px(tang_ui::results::icon_size()))
            .flex_none()
            .rounded(px(tang_ui::tokens::RADIUS_TILE))
            .bg(c(popup::muted(t)))
            .shadow(tang_ui::hard_shadow(t.text(), 2.0, 2.0))
            .flex()
            .items_center()
            .justify_center()
            .ty(Type::H4)
            .text_color(c(t.text()))
            .child(if action == ProfileAction::EndSession { "⏻" } else { "P" });
        let key = format!("action:{action:?}");
        div()
            .id(SharedString::from(key.clone()))
            .relative()
            .h(px(row_h() + st + sb))
            .mt(px(-st)).mb(px(-sb))
            .block_mouse_except_scroll()
            .pl(px(tang_ui::results::metrics::INSET)).pr(px(tang_ui::results::metrics::INSET))
            .flex()
            .items_center()
            .gap(px(tang_ui::results::metrics::GAP))
            .ty(Type::H4)
            .child(tile)
            .children(crumb.filter(|_| show_crumb).map(|s| div().flex_none().ty(Type::P).text_color(c(t.text_dim())).child(s)))
            .child(name_el(fit.name_whole, c(t.text())).child(StyledText::new(label).with_highlights(highlights)))
            .on_mouse_down(MouseButton::Left, cx.listener({
                let key = key.clone();
                move |v, e: &MouseDownEvent, _w, _cx| v.press = Some((tang_core::AppId(key.clone()), Instant::now(), e.position.y.into()))
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, _: &MouseUpEvent, _w, cx| {
                let Some((pid, at, _)) = v.press.take() else { return };
                if v.menu_open() || pid.0 != key || at.elapsed() >= LONG_PRESS {
                    return;
                }
                v.run_profile_action(action);
                cx.notify();
            }))
    }

    /// A Settings-screen result: gear tile, title, dim "Parent ›" breadcrumb
    /// when it opens a parent screen, and a GrapheneOS tag. Tap opens it; no
    /// long-press menu.
    fn setting_row(&self, hit: &SettingHit, row_w: f32, (st, sb): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let cat = settings_catalog();
        let e = &cat.entries[hit.index];
        let label: SharedString = e.title.clone().into();
        // Layout [gear][Parent ›][title][tag]: the tag drops whole first, then
        // the leading breadcrumb whole, then the title ellipsizes.
        let crumb = cat.parent_label(e).map(|p| format!("{p} ›"));
        let avail = tang_ui::results::name_room(row_w, tang_ui::results::icon_size(), false);
        let name_w = text_w(window, &label, Type::H4);
        let tag_ws: Vec<f32> = if e.grapheneos { vec![tag_w(window, "GrapheneOS")] } else { vec![] };
        let crumb_w = crumb.as_deref().map_or(0.0, |s| text_w(window, s, Type::P));
        let fit = tang_ui::results::fit(avail, name_w, crumb_w, &tag_ws, 0.0);
        let (show_crumb, kept) = (fit.lead, fit.tags);
        let highlights = label
            .char_indices()
            .enumerate()
            .filter(|(ci, _)| hit.indices.contains(&(*ci as u32)))
            .map(|(_, (b, ch))| (b..b + ch.len_utf8(), HighlightStyle { color: Some(c(t.highlight()).into()), ..Default::default() }))
            .collect::<Vec<_>>();
        let tile = div()
            .size(px(tang_ui::results::icon_size()))
            .flex_none()
            .rounded(px(tang_ui::tokens::RADIUS_TILE))
            .bg(c(popup::muted(t)))
            .shadow(tang_ui::hard_shadow(t.text(), 2.0, 2.0))
            .flex()
            .items_center()
            .justify_center()
            .child(gear_glyph(c(t.text()), tang_ui::results::gear_size()));
        let id = e.id.clone();
        div()
            .id(SharedString::from(format!("setting-{}", e.id)))
            .relative()
            .flex_none()
            .h(px(row_h() + st + sb))
            .mt(px(-st)).mb(px(-sb))
            .block_mouse_except_scroll()
            .pl(px(tang_ui::results::metrics::INSET)).pr(px(tang_ui::results::metrics::INSET))
            .flex()
            .items_center()
            .gap(px(tang_ui::results::metrics::GAP))
            .ty(Type::H4)
            .child(tile)
            .children(crumb.filter(|_| show_crumb).map(|s| div().flex_none().ty(Type::P).text_color(c(t.text_dim())).child(s)))
            .child(name_el(fit.name_whole, c(t.text())).child(StyledText::new(label).with_highlights(highlights)))
            // motion: static (fixed per app; the menu animates as a whole)
            .children((kept > 0).then(|| tang_ui::tag(t, "GrapheneOS").flex_none()))
            .on_mouse_down(MouseButton::Left, cx.listener({
                let key = format!("setting:{id}");
                move |v, e: &MouseDownEvent, _w, _cx| v.press = Some((tang_core::AppId(key.clone()), Instant::now(), e.position.y.into()))
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, _: &MouseUpEvent, _w, cx| {
                // Pair with this row's own mouse-down (like app rows): a scroll
                // or a press that started elsewhere clears/mismatches `press`.
                let Some((pid, at, _)) = v.press.take() else { return };
                if v.menu_open() || pid.0 != format!("setting:{id}") || at.elapsed() >= LONG_PRESS {
                    return;
                }
                v.launch_setting(&id);
                cx.notify();
            }))
    }

    /// Long-press popup for `m` (Pixel layout, Tang styling); `p` = open progress (0..1).
    /// Returns the card and the notch.
    fn menu_view(&self, m: &Menu, p: f32, vw: f32, vh: f32, top: f32, bottom: f32, inset_l: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.themes.active();
        // Spec Q reduce motion: every menu motion collapses to its end state.
        let k = self.menu_k(cx);
        let Some(&ai) = self.by_id.get(&m.id) else { return vec![] };
        let app_label = self.apps[ai].label.clone();
        let rows: Vec<&MenuItem> = m.items.iter().filter(|it| it.is_row()).collect();
        let width = (vw - 32.0 - inset_l).min(popup::MAX_W);
        let (row_top, row_bottom) = self.menu_anchor(m);
        // Safe area: below the status bar, above the keyboard/nav bar.
        let perms = self.apps[ai].perms.clone();
        let fs = tang_ui::font_scale();
        // Rows grow with the font (max(40 dp, content)); the card holds them.
        let perm_rows_h: f32 = perms.iter().map(|(p, g)| popup::perm_row_height(fs, p.sublabel(*g).is_some())).sum();
        let natural = popup::natural_height(rows.len(), perm_rows_h, true, fs, width);
        let place = tang_core::menu::place(row_top, row_bottom, top, vh - bottom, popup::GAP, natural);
        // Natural when it fits, else the side's space, never below min_h.
        let card_h = place.height(natural, popup::min_height(true, fs, width));

        // Scale + fade from the anchor on the open spring: GPUI divs have no
        // transform, so the card grows from the row's side (offset + width).
        let style = popup::open_style(p);
        let slide = style.slide;
        // Tiles: centre the card over the pressed icon, kept on screen.
        let left = match m.x {
            Some(x) => (x - width / 2.0).clamp(16.0 + inset_l, (vw - 16.0 - width).max(16.0 + inset_l)),
            None => 16.0 + inset_l,
        };
        // Spec Q: the shadow drops in over the last tenth of the open.
        let sh = popup::SHADOW * ((p - 0.9) / 0.1).clamp(0.0, 1.0);
        // No shadow at all until it drops in: a zero-offset hard shadow still
        // fills the card's rect and tints it pink through the fading card.
        let mut card = popup::card(t)
            .shadow(if sh > 0.05 && !tang_ui::skin::on() { tang_ui::hard_shadow(t.accent(), sh, sh) } else { Vec::new() })
            .id("menu")
            .flex_none()
            .w(px(width * style.width))
            // Fixed to the taller tab so switching tabs never moves the card.
            .h(px(card_h))
            .opacity(style.opacity)
            .py(px(popup::PAD))
            .flex()
            .flex_col()
            // The card clips; only the rows list scrolls, so the header and
            // the action buttons stay visible however short the space is.
            .overflow_hidden()
            .occlude();

        // Spec Q pop-in: header 0, tab bar 1, rows 2… (footer after the rows).
        let pop = |idx: usize| {
            let (rise, op, moving) = tang_ui::menu::pop_in_style(tang_ui::menu::pop_in_at(m.opened, idx), tang_ui::pill::reduce_motion() || !(self.anim_scale > 0.0));
            if moving {
                self.icons_moving.set(true);
            }
            (rise, op)
        };
        let (r0, o0) = pop(0);
        card = card.child(div().relative().top(px(r0)).opacity(o0).child(popup::header(t, &app_label, fs)));
        card = card.children(self.a11y.mark("menu-pane", tang_core::a11y::Role::Pane, tang_core::a11y::menu_pane(&app_label), tang_core::a11y::flag::DISMISSABLE));
        let (r1, o1) = pop(1);
        // Spec Q tab switch: pill slide + stretch, list slide, glyph moment.
        let tm = popup::tab_motion_from(m.tab_from, m.tab_retap, m.perms_tab as usize, m.tab_changed_at, Instant::now(), k);
        if tm.moving {
            self.icons_moving.set(true);
        }
        let tabs_w = width * style.width - 2.0 * (popup::BORDER + popup::INSET + popup::TAB_INSET);
        card = card.child(div().relative().top(px(r1)).opacity(o1).child(self.menu_tabs(m.perms_tab, tm, tabs_w, cx)));

        // Popup rows MAY ellipsize (spec H / ROADMAP 3.7: "Popup rows and titles
        // may ellipsize"); grid labels never do. The long label is picked only
        // when it measures whole in the same dp geometry the row is drawn with
        // (px 8 + 12 dp gap, not rem-based spacing).
        let label_avail = width - 2.0 * popup::PAD - 24.0 - popup::SHORTCUT_ICON - 12.0;
        let action_h = popup::action_row_height(fs);
        let action_slop = popup::action_slop(fs);
        let ts = cx.text_system().clone();
        // Padded by the slop so the first and last rows' 48 dp hits stay inside the clip.
        let mut list = div().id("menu-rows").size_full().flex().flex_col().py(px(action_slop)).overflow_y_scroll().track_scroll(&m.scroll);
        // B16 (P4 insert): a notification arriving or clearing while the menu is
        // open grows / closes its row; text fades with it.
        let nl = self.tog(70, tkey(&m.id), self.notif_for(&m.id).is_some()).clamp(0.0, 1.0);
        if self.notif_for(&m.id).is_none() && nl > 0.0 {
            list = list.child(div().flex_none().h(px(44.0 * nl)));
        }
        if let Some(n) = self.notif_for(&m.id) {
            // Long-press shows the newest notification, as on Pixel.
            list = list.child(
                div().mx(px(popup::PAD)).px(px(8.0)).py_1().flex().flex_col().flex_none()
                    .max_h(px(if nl >= 1.0 { 400.0 } else { 44.0 * nl })).overflow_hidden().opacity(nl)
                    .child(div().ty(Type::P).text_color(c(t.text())).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis()
                        .child(if n.count > 1 { format!("{} · {}", n.title, n.count) } else { n.title.clone() }))
                    // motion: static (part of the notification row, which grows in / closes as one: B16)
                    .when(!n.text.is_empty(), |d| d.child(div().ty(Type::Details).text_color(c(t.text_dim())).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(n.text.clone()))),
            );
        }
        for (n, item) in rows.iter().enumerate() {
            let (icon, label): (AnyElement, SharedString) = match item {
                MenuItem::Open => (
                    popup::row_lead(popup::Glyph::Open, c(t.text())).into_any_element(),
                    "Open".into(),
                ),
                MenuItem::Shortcut(k) => {
                    let Some(s) = m.shortcuts.get(*k) else { continue };
                    let icon = match m.icons.get(*k).cloned().flatten() {
                        Some(im) => img(im).size(px(popup::SHORTCUT_ICON)).into_any_element(),
                        None => div()
                            .size(px(popup::SHORTCUT_ICON))
                            .rounded(px(popup::SHORTCUT_ICON))
                            .bg(c(popup::muted(t)))
                            .into_any_element(),
                    };
                    (icon, s.pick_label(|l| tang_ui::measure_cx(&ts, l, Type::P) <= label_avail).to_string().into())
                }
                MenuItem::Widgets => (
                    div().size(px(popup::SHORTCUT_ICON)).flex().items_center().justify_center()
                        // 2×2 tiles glyph (fonts lack a widgets symbol).
                        .child(div().flex().flex_col().gap(px(2.0)).children((0..2).map(|_| div().flex().gap(px(2.0)).children((0..2).map(|_| div().size(px(8.0)).rounded(px(2.0)).border_2().border_color(c(t.text())))))))
                        .into_any_element(),
                    "Widgets".into(),
                ),
                MenuItem::AddHome | MenuItem::AddDock | MenuItem::Unpin => (
                    div().size(px(popup::SHORTCUT_ICON)).flex().items_center().justify_center().text_color(c(t.text()))
                        .child(if matches!(item, MenuItem::Unpin) { "−" } else { "+" }).into_any_element(),
                    match item {
                        MenuItem::AddHome => "Add to home screen",
                        MenuItem::AddDock => "Add to dock",
                        // Literal, and short enough for one line at font 1.3+.
                        _ => match &m.from {
                            lay::Instance::Dock(_) => "Remove from dock",
                            lay::Instance::Folder(_) => "Remove from folder",
                            _ => "Remove from home screen",
                        },
                    }
                    .into(),
                ),
                _ => continue,
            };
            let (id, y, item, from) = (m.id.clone(), m.y, (*item).clone(), m.from.clone());
            let sid = match &item {
                MenuItem::Shortcut(k) => m.shortcuts.get(*k).map(|s| s.id.clone()),
                _ => None,
            };
            // Long-press a shortcut row, then drag it out to pin it to home.
            let sc_drag = match (&item, &sid) {
                (MenuItem::Shortcut(k), Some(sid)) => m.shortcuts.get(*k).map(|sc| lay::PinnedShortcut { app: id.clone(), id: sid.clone(), label: sc.label.clone() }),
                _ => None,
            };
            let entity = cx.entity().downgrade();
            let row_n = n;
            let sc_press = sc_drag.map(|sc| {
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        // Clip to the scrolled list: a row under the pinned chrome must not claim presses there.
                        let visible = bounds.intersect(&window.content_mask().bounds);
                        if visible.size.width <= px(0.0) || visible.size.height <= px(0.0) {
                            return;
                        }
                        let (entity, sc) = (entity.clone(), sc.clone());
                        window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                            if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) {
                                return;
                            }
                            let Some(entity) = entity.upgrade() else { return };
                            entity.update(cx, |v, cx| {
                                v.buzz(actions::Haptic::LongPress);
                                if let Some(m) = v.menu.as_mut() {
                                    m.held = Some((row_n, Instant::now()));
                                }
                                v.drag = Some(Drag { item: Item::Shortcut(sc.clone()), from: lay::Source::External, start: e.position, pos: e.position, lifted: false, lifted_at: None });
                                cx.notify();
                            });
                            window.prevent_default();
                            cx.stop_propagation();
                        });
                    },
                )
                .absolute()
                .inset_0()
            });
            let (rr, ro) = pop(2 + n);
            // Spec Q drag lift: the held shortcut row's band rises 4 dp up-left on
            // LIFT_SPRING over a static 4 dp text shadow (reads as 8, like an icon lift).
            let dragging = self.drag.as_ref().is_some_and(|d| matches!(d.item, Item::Shortcut(_)));
            let held = m.held.filter(|(k, _)| *k == n && dragging);
            // The drag ended on this row: note the drop once, then settle.
            if m.held.is_some_and(|(k, at)| k == n && !dragging && m.dropped.get().is_none_or(|(_, d)| d < at)) {
                m.dropped.set(Some((n, Instant::now())));
            }
            let lift = match held {
                Some((_, at)) => {
                    let (l, moving) = popup::drag_lift(at, Instant::now(), k);
                    if moving {
                        self.icons_moving.set(true);
                    }
                    Some(l)
                }
                None => m.dropped.get().filter(|(r, _)| *r == n && !dragging).and_then(|(_, at)| {
                    let (l, moving) = popup::drop_settle(at, Instant::now(), k);
                    if moving {
                        self.icons_moving.set(true);
                    }
                    moving.then_some(l)
                }),
            };
            let band = |d: gpui::Div| d.absolute().top(px(2.0)).bottom(px(2.0)).left(px(4.0)).right(px(4.0)).rounded(px(popup::RADIUS - popup::PAD));
            let hit_slop = if action_slop > 0.0 { action_slop + 0.5 } else { 0.0 };
            let (st, sb) = ends_slop(n == 0, n + 1 == rows.len(), hit_slop);
            let shadow = lift.map(|_| {
                band(div()).top(px(st + 2.0 + popup::SHADOW)).bottom(px(sb + 2.0 - popup::SHADOW)).left(px(popup::PAD + 4.0 + popup::SHADOW)).right(px(popup::PAD + 4.0 - popup::SHADOW)).bg(c(t.text()))
            });
            let l = lift.unwrap_or(0.0);
            // Hit = the band's pitch, split at the divider so the row under the
            // finger wins; the first / last rows extend by the slop into the
            // list padding (J/M). Half a dp extra so snapping never rounds under.
            list = list.child(div().id(("menu-row-hit", n)).relative().flex_none().top(px(rr)).mt(px(-st)).mb(px(-sb)).pt(px(st)).pb(px(sb)).block_mouse_except_scroll().opacity(ro).children(shadow).children(sc_press).child(
                popup::row_band(action_h)
                    .id(("menu-row", n))
                    .relative()
                    // Node = the hit area: slop only at the list's ends (as `st`/`sb`), so
                    // neighbouring rows' nodes touch instead of overlapping.
                    .children(self.a11y.mark_box(
                        format!("menu-row/{n}"),
                        tang_core::a11y::Role::Button,
                        if matches!(item, MenuItem::Open) { format!("Open {app_label}") } else { label.to_string() },
                        tang_core::a11y::flag::CLICKABLE | if matches!(item, MenuItem::Shortcut(_)) { tang_core::a11y::flag::LONG_CLICKABLE } else { 0 },
                        0.0,
                        (st, sb),
                    ))
                    .top(px(-l))
                    .left(px(-l))
                    .when(self.tog(210, n as u64, lift.is_some()) > 0.0, |d| d.child(band(div()).bg(tang_ui::enter::fade(c(popup::muted(t)), self.tog(210, n as u64, lift.is_some()).clamp(0.0, 1.0)))))
                    .active(|d| d.bg(c(popup::muted(t))))
                    .child(icon)
                    .child(popup::row_label(c(t.text()), label))
                    // Shortcut rows: 6-dot handle at the right edge — long-press and drag pins it.
                    // motion: static (per-row handle, fixed for the row's life)
                    .when(matches!(item, MenuItem::Shortcut(_)), |d| d.child(div().flex_none().px_1().child(drag_dots(c(t.text_dim()))))),
            ).on_click(cx.listener(move |v, _, w, cx| {
                        let scale = w.scale_factor();
                        let width: f32 = w.viewport_size().width.into();
                        v.close_menu();
                        if item == MenuItem::Widgets {
                            let pkg = v.by_id.get(&id).map(|&i| v.raw[i].pkg.clone());
                            v.menu = None;
                            v.open_widget_picker(pkg, cx);
                            cx.notify();
                            return;
                        }
                        if matches!(item, MenuItem::AddHome | MenuItem::AddDock | MenuItem::Unpin) {
                            if item == MenuItem::Unpin {
                                // Launcher3 Remove: only the pressed instance, behind Undo
                                // (same snackbar and exit motion as drag-to-Remove).
                                let before = v.layout.clone();
                                let ws = v.current_ws();
                                if v.layout.remove_instance(ws, &id, &from) {
                                    v.removed_with_undo(before, vec![], cx);
                                    // Folder dissolved under the open ring: close it.
                                    if v.folder_open.as_ref().is_some_and(|f| v.layout.folder(f).is_none()) {
                                        v.close_folder();
                                    }
                                    v.search.set_text("");
                                    v.blur_field();
                                }
                                cx.notify();
                                return;
                            }
                            let (cols, rows) = v.home_dims;
                            let ok = match item {
                                MenuItem::AddHome => v.layout.pin_home(&id, cols.max(4), rows.max(1)),
                                MenuItem::AddDock => v.layout.pin_dock(v.current_ws(), &id),
                                _ => {
                                    v.layout.unpin(v.current_ws(), &id);
                                    true
                                }
                            };
                            if ok {
                                v.save_layout(cx);
                                v.search.set_text("");
                                v.blur_field();
                            } else {
                                log::info!("pin {}: no room", id.0);
                            }
                            cx.notify();
                            return;
                        }
                        match &sid {
                            None => {
                                v.menu = None;
                                v.launch_id(&id, y, scale, width, cx);
                            }
                            Some(sid) => {
                                let Some(r) = v.by_id.get(&id).map(|&i| v.raw[i].clone()) else { return };
                                let top = ((y - row_h() / 2.0) * scale) as i32;
                                let bounds = [0, top, (width * scale) as i32, top + (row_h() * scale) as i32];
                                if actions::start_shortcut(&r, sid, bounds) {
                                    v.state.usage.record(&id, now());
                                    v.find.hits.borrow_mut().clear();
                                    v.save_state(cx);
                                    v.search.set_text("");
                                    v.menu = None;
                                    v.blur_field();
                                }
                            }
                        }
                        cx.notify();
                    })));
        }

        let mut list = Some(list);

        let buttons = m.items.iter().filter(|it| !it.is_row()).enumerate().map(|(n, item)| {
            let (glyph, _label) = match item {
                MenuItem::AppInfo => (popup::Glyph::Info, "App info"),
                MenuItem::Uninstall => (popup::Glyph::Uninstall, "Uninstall"),
                MenuItem::UninstallUpdates => (popup::Glyph::UninstallUpdates, "Uninstall updates"),
                MenuItem::Pause => (popup::Glyph::Pause, "Pause"),
                _ => (popup::Glyph::Hide, "Hide"),
            };
            let (id, item) = (m.id.clone(), item.clone());
            // Pop-in follows the list in spec Q's index sequence (header 0, tabs 1, rows 2…).
            let rows = m.items.iter().filter(|it| it.is_row()).count() + m.shortcuts.len();
            let disabled = matches!(item, MenuItem::Hide) && m.hide_blocked;
            let motion = tang_ui::menu::RoundButtonMotion {
                pressed: m.btn_down == Some(n),
                disabled,
                released_at: m.btn_released.filter(|(k, _)| *k == n).map(|(_, at)| at),
                appear_at: Some(tang_ui::icon::stagger(m.opened + Duration::from_millis(60), (2 + rows + n).min(8))),
                ..Default::default()
            };
            let (button, moving) = tang_ui::menu::round_button_ex(t, ("menu-rb", n), glyph, motion, k <= 0.0);
            if moving {
                self.icons_moving.set(true);
            }
            let ax_btn = match item {
                MenuItem::AppInfo => tang_core::a11y::MenuButton::AppInfo,
                MenuItem::Uninstall => tang_core::a11y::MenuButton::Uninstall,
                MenuItem::UninstallUpdates => tang_core::a11y::MenuButton::UninstallUpdates,
                MenuItem::Pause => tang_core::a11y::MenuButton::Pause,
                _ => tang_core::a11y::MenuButton::Hide,
            };
            div()
                .id(("menu-btn", n))
                .flex_none()
                .relative()
                .children(self.a11y.mark(format!("menu-btn/{n}"), tang_core::a11y::Role::Button, tang_core::a11y::menu_button(ax_btn, &app_label), tang_core::a11y::flag::CLICKABLE))
                .child(button)
                .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, _w, cx| {
                    if let Some(m) = v.menu.as_mut() {
                        m.btn_down = Some(n);
                    }
                    cx.notify();
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(move |v, _: &MouseUpEvent, _w, cx| {
                    if let Some(m) = v.menu.as_mut() {
                        m.btn_down = None;
                        m.btn_released = Some((n, Instant::now()));
                    }
                    cx.notify();
                }))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    if disabled {
                        // Spec Q: a disabled action shakes the card; it stays open.
                        if let Some(m) = v.menu.as_mut() {
                            m.reject_at = Some(Instant::now());
                        }
                        actions::toast("Couldn't hide: fix config.toml first");
                        cx.notify();
                        return;
                    }
                    if let Some(m) = v.menu.as_mut() {
                        m.close_tap = true;
                    }
                    v.close_menu();
                    let raw = v.by_id.get(&id).map(|&i| v.raw[i].clone());
                    match (&item, raw) {
                        (MenuItem::AppInfo, Some(r)) => actions::app_info(&r),
                        (MenuItem::Uninstall | MenuItem::UninstallUpdates, Some(r)) => actions::uninstall(&r),
                        (MenuItem::Pause, Some(r)) => actions::pause_app(&r.pkg),
                        (MenuItem::Hide, _) => {
                            v.menu = None;
                            v.hide_app(&id);
                        }
                        _ => {}
                    }
                    cx.notify();
                }))
        });
        let buttons = buttons.collect::<Vec<_>>();
        let mut buttons = Some(buttons);
        // Each tab's content: the actions list + button footer, or the permissions list.
        let mut tab_content = |perms_tab: bool| -> AnyElement {
            if perms_tab {
                return self.perm_list(m, &perms, width, cx).into_any_element();
            }
            let list = list.take().unwrap_or_else(|| div().id("menu-rows"));
            let buttons = buttons.take().unwrap_or_default();
            div().flex_1().min_h_0().flex().flex_col().child(self.menu_scroll(m, list, cx)).child(
                // Footer: 48 dp button row (36 dp stickers in touching 48 dp
                // targets from the 12 dp inset), the divider on its top edge.
                div()
                    .id("menu-footer")
                    .flex_none()
                    // 48 dp targets below the 1 dp divider: the divider must not
                    // clip the buttons to 47 dp (J).
                    .h(px(popup::ACT_FOOTER + popup::DIVIDER))
                    // Narrow cards never shrink a target: the row scrolls.
                    .overflow_x_scroll()
                    .mx(px(12.0))
                    .border_t_1()
                    .border_color(ca(t.text(), 0x40))
                    .flex()
                    .items_center()
                    .children(buttons),
            )
            .into_any_element()
        };
        // The incoming tab slides in from 16 dp on the far side and fades in; the
        // outgoing one slides 16 dp away and fades out. The card height is fixed.
        let mut content = div().relative().flex_1().min_h_0().flex().flex_col().overflow_hidden();
        // Device check: on the mobile renderer a parent's opacity does not
        // reliably fade the rows' text, so the two lists are never drawn
        // together. The outgoing one is drawn only while it is still visible
        // (first half of the slide), the incoming one only once it has started
        // fading in. Their slides still apply, and the card height is fixed.
        if let Some((dx, op)) = tm.out.filter(|o| o.1 > 0.0) {
            let out = tab_content(!m.perms_tab);
            content = content.child(div().absolute().top_0().bottom_0().left(px(dx)).w_full().flex().flex_col().opacity(op).child(out));
        }
        let inc_shown = tm.out.map_or(true, |o| o.1 <= 0.0) && tm.inc.1 > 0.0;
        let inc = if inc_shown { tab_content(m.perms_tab) } else { div().into_any_element() };
        card = card.child(content.child(div().relative().flex_1().min_h_0().left(px(tm.inc.0)).flex().flex_col().opacity(tm.inc.1).child(inc)));
        // Spec Q: record where the card sits so a held shortcut knows when it leaves.
        let card_cell = m.card.clone();
        card = card.child(div().absolute().inset_0().child(canvas(|_, _, _| {}, move |bounds, _, _, _| card_cell.set(Some(bounds))).size_full()));

        // Notch pointing at the pressed row's icon (row px_3 + half icon),
        // kept clear of the card's rounded corner.
        let icon_x = m.x.unwrap_or(tang_ui::results::metrics::INSET + tang_ui::results::icon_size() / 2.0 + inset_l);
        // Shrink toward the notch, not the left edge (no drift on close).
        let frac = ((icon_x - left) / width).clamp(0.0, 1.0);
        let left = left + width * (1.0 - style.width) * frac;
        let nx = popup::notch_left(icon_x, left, width * style.width);
        // Spec Q: a tapped disabled action shakes the whole card at half travel.
        let (shake, shaking) = m.reject_at.map_or((0.0, false), |at| popup::card_shake(at, Instant::now(), k));
        if shaking {
            self.icons_moving.set(true);
        }
        let mut notch = div().absolute().left(px(nx + shake)).opacity(style.opacity)
            .child(popup::notch(c(t.surface()), c(t.text()), place.above));
        // Overlap the card's 2px border so the triangle reads as part of it.
        notch = if place.above {
            notch.bottom(px(vh - row_top + popup::GAP - slide - popup::NOTCH + popup::BORDER))
        } else {
            notch.top(px(row_bottom + popup::GAP - slide - popup::NOTCH + popup::BORDER))
        };
        // Spec Q (no subtree scaling in GPUI): the content keeps its final
        // layout inside a box that grows from the notch side, H·(0.3 + 0.7p).
        let grow = (0.3 + 0.7 * p).clamp(0.0, 1.06);
        let room = popup::SHADOW;
        let mut clip = div()
            .absolute()
            .left(px(left + shake))
            .w(px(width * style.width + room))
            .h(px(card_h * grow + room))
            .overflow_hidden()
            .flex()
            .flex_col()
            .when(place.above, |d| d.justify_end().pb(px(room)))
            .child(card);
        clip = if place.above {
            clip.bottom(px(vh - row_top + popup::GAP - slide - room))
        } else {
            clip.top(px(row_bottom + popup::GAP - slide))
        };
        vec![clip.into_any_element(), notch.into_any_element()]
    }
}

impl LauncherView {
    /// The pressed tile's icon redrawn above the scrim in its lifted state
    /// (with its notification dot); not interactive, so the long-press's
    /// drag carries on underneath.
    fn menu_anchor_icon(&self, m: &Menu, b: gpui::Bounds<gpui::Pixels>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.themes.active();
        let &i = self.by_id.get(&m.id)?;
        let size = f32::from(b.size.width);
        let face = match self.icons.get(&m.id) {
            Some((_, image)) => img(image.clone()).size(px(size)).into_any_element(),
            None => tang_ui::letter_face(t, size, &self.apps[i].label).into_any_element(),
        };
        let motion = tang_ui::IconMotion { lifted: m.closing.is_none(), ..Default::default() };
        let (el, moving) = tang_ui::animated_icon_ex(t, SharedString::from(format!("menu-anchor-{}", m.id.0)), motion, size, face, self.menu_k(cx) <= 0.0);
        if moving {
            self.icons_moving.set(true);
        }
        Some(
            div()
                .absolute()
                .left(b.origin.x)
                .top(b.origin.y)
                .size(px(size))
                .child(el)
                .children({
                    // C16: the anchor icon's badge follows the same pop in / out.
                    let badge = self.notif_for(&m.id).map_or(NotifBadge::None, |n| NotifBadge::for_count(n.count.max(1)));
                    let s = self.tog(223, tkey(&m.id), badge != NotifBadge::None);
                    notif_badge(t, badge, size, s)
                })
                .into_any_element(),
        )
    }

    /// The pressed icon this frame (tiles): its painted bounds.
    fn menu_icon(&self, m: &Menu) -> Option<gpui::Bounds<gpui::Pixels>> {
        m.x?;
        self.icon_anchor.iter().rev().find(|(_, id)| *id == m.id).map(|(b, _)| *b)
    }

    /// Top and bottom of the menu's anchor: a tile's lifted icon (its
    /// bounds raised by LIFT), else the 40 dp result row around `m.y`.
    fn menu_anchor(&self, m: &Menu) -> (f32, f32) {
        match self.menu_icon(m) {
            Some(b) => (f32::from(b.top()) - tang_ui::icon::motion::LIFT, f32::from(b.bottom())),
            None => (m.y - row_h() / 2.0, m.y + row_h() / 2.0),
        }
    }

    /// The menu list with its scroll cue (bottom fade + thumb) laid over
    /// it; only this part of the card scrolls.
    fn menu_scroll(&self, m: &Menu, list: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let view_h = f32::from(m.scroll.bounds().size.height);
        let max = f32::from(m.scroll.max_offset().y);
        let scroll = -f32::from(m.scroll.offset().y);
        // Spec Q overscroll: past either end the content offsets 8·tanh(o/8) dp,
        // springing back on SETTLE_SPRING on release. Reduce motion: none.
        let k = self.menu_k(cx);
        let off = if let Some((from, at)) = m.over_release {
            let (o, moving) = popup::overscroll_return(from, at, Instant::now(), k);
            if moving {
                self.icons_moving.set(true);
            }
            o
        } else {
            if m.overscroll != 0.0 {
                // Keep frames coming so the release (no more events) is seen.
                self.icons_moving.set(true);
            }
            popup::overscroll_offset(m.overscroll)
        };
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            // Redraw the cue as the list moves.
            .child(list.relative().top(px(off)).on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, _w, cx| {
                if let Some(m) = v.menu.as_mut() {
                    m.overscroll_event(e);
                }
                cx.notify();
            })))
            .children(popup::scroll_cue(t, view_h, view_h + max, scroll))
    }

    /// Icon tab bar (design "tabs2"): a muted pill split into two segments,
    /// bolt = Actions, shield = Permissions; the selected one is filled with
    /// the text colour and its glyph drawn in `bg`. 48 dp tall hits.
    fn menu_tabs(&self, perms_tab: bool, tm: popup::TabMotion, inner_w: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let seg_h = popup::TABS_H - 2.0 * popup::TAB_INSET;
        // Spec Q: one selected pill slides between the segments (LIFT_SPRING),
        // stretching × (1 + 0.4·sin(π·p)) mid-travel about its centre.
        let seg_w = inner_w.max(0.0) / 2.0;
        let (pos, wf) = tm.pill;
        let pill = div()
            .absolute()
            .top(px(popup::TAB_INSET))
            .left(px(popup::TAB_INSET + pos * seg_w + seg_w * (1.0 - wf) / 2.0))
            .w(px(seg_w * wf))
            .h(px(seg_h))
            .rounded(px(seg_h / 2.0))
            .map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(seg_h / 2.0, tang_ui::skin::Kind::Pill)) } else { d.bg(c(t.text())) });
        let tab = |n: usize, glyph: popup::Glyph, selected: bool| {
            // 48 dp tall hit overlay over the 24 dp segment.
            let pad = (48.0 - seg_h) / 2.0;
            // Still 48 dp, but ending at the strip's bottom edge so it never
            // reaches into the first row's target (it may rise into the header).
            let below = (pad - popup::TAB_INSET).max(0.0);
            let hit = div()
                .id(("menu-tab-hit", n))
                .absolute()
                .left_0()
                .right_0()
                .top(px(-pad - below))
                .bottom(px(-pad + below))
                // The node reports the 48 dp hit, not the 20 dp segment (J).
                .children(self.a11y.mark(
                    format!("menu-tab/{n}"),
                    tang_core::a11y::Role::Button,
                    tang_core::a11y::tab(if n == 0 { "Actions" } else { "Permissions" }, n + 1, 2),
                    tang_core::a11y::flag::CLICKABLE | if selected { tang_core::a11y::flag::SELECTED } else { 0 },
                ))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    let k = v.menu_k(cx);
                    if let Some(m) = v.menu.as_mut().filter(|m| m.perms_tab != (n == 1)) {
                        // Start from the pill's current position, so a re-tap
                        // mid-switch never snaps it (or flashes the old list).
                        let now = Instant::now();
                        let cur = popup::tab_motion_from(m.tab_from, m.tab_retap, m.perms_tab as usize, m.tab_changed_at, now, k);
                        m.tab_from = cur.pill.0;
                        m.tab_retap = cur.moving;
                        m.tab_changed_at = Some(now);
                        m.perms_tab = n == 1;
                        m.overscroll = 0.0;
                        m.over_release = None;
                    }
                    cx.notify();
                }));
            div()
                .id(("menu-tab", n))
                .relative()
                .flex_1()
                .h(px(seg_h))
                .rounded(px(seg_h / 2.0))
                .flex()
                .items_center()
                .justify_center()
                .active(|d| d.opacity(0.7))
                // The new tab's glyph plays its moment (bolt zaps, shield nods).
                .child({
                    let (bump, prog) = if selected { tm.glyph } else { (0.0, 1.0) };
                    div().size(px(popup::TAB_GLYPH)).child(popup::glyph_moment(glyph, c(match (selected, tang_ui::skin::on()) { (true, true) => t.accent(), (true, false) => t.bg(), _ => t.text() }), popup::TAB_GLYPH, bump, prog))
                })
                .child(hit)
        };
        div()
            .flex_none()
            .mx(px(popup::INSET))
            .mb(px(popup::TABS_GAP))
            .h(px(popup::TABS_H))
            .p(px(popup::TAB_INSET))
            .rounded(px(popup::TABS_H / 2.0))
            .map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(popup::TABS_H / 2.0, tang_ui::skin::Kind::Well)) } else { d.bg(c(popup::muted(t))) })
            .relative()
            .flex()
            .child(pill)
            .child(tab(0, popup::Glyph::Bolt, !perms_tab))
            .child(tab(1, popup::Glyph::Shield, perms_tab))
    }

    /// Permissions tab: one 40 dp row (48 dp hit) per permission with a
    /// read-only switch; any row opens the app's system details page for its
    /// profile. Tang never flips a permission itself. Footer pinned.
    fn perm_list(&self, m: &Menu, perms: &[(tang_core::Perm, tang_core::Grant)], width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let fs = tang_ui::font_scale();
        // Pad top and bottom by the first/last row's slop (like the actions
        // list) so their whole 48 dp hit and node sit inside the scroll clip.
        let edge = |p: Option<&(tang_core::Perm, tang_core::Grant)>| {
            p.map_or(0.0, |(perm, g)| ((popup::ROW_HIT - popup::perm_row_height(fs, perm.sublabel(*g).is_some())) / 2.0).max(0.0) + 0.5)
        };
        let mut list = div().id("menu-perms").size_full().flex().flex_col().pt(px(edge(perms.first()))).pb(px(edge(perms.last()))).overflow_y_scroll().track_scroll(&m.scroll);
        if perms.is_empty() {
            let primary = self.by_id.get(&m.id).is_some_and(|&i| self.raw[i].primary);
            let msg = if primary { "This app ain't askin' for a dang thang." } else { "Tang can't peek into this profile." };
            list = list.child(div().flex_none().h(px(popup::ROW_H)).px(px(16.0)).flex().items_center().ty(Type::P).text_color(c(t.text_dim())).child(msg));
        }
        let fs = tang_ui::font_scale();
        for (n, (perm, grant)) in perms.iter().enumerate() {
            let id = m.id.clone();
            let sub = perm.sublabel(*grant);
            // Grows with the text: max(40 dp, content), so a sub-line never
            // draws over the next row (font scale 2.0).
            let row_h = popup::perm_row_height(fs, sub.is_some());
            let slop = ((popup::ROW_HIT - row_h) / 2.0).max(0.0) + 0.5;
            // ≥ 48 dp hit area over the visual row.
            let hit = div()
                .id(("perm-hit", n))
                .absolute()
                .left_0()
                .right_0()
                .top(px(-slop))
                .bottom(px(-slop))
                .children(self.a11y.mark(
                    format!("menu-perm/{n}"),
                    tang_core::a11y::Role::Toggle,
                    tang_core::a11y::perm(perm.label(), grant.is_on()),
                    tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::CHECKABLE | if grant.is_on() { tang_core::a11y::flag::CHECKED } else { 0 },
                ))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    v.close_menu();
                    if let Some(r) = v.by_id.get(&id).map(|&i| v.raw[i].clone()) {
                        actions::app_info(&r);
                    }
                    cx.notify();
                }));
            let text = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(div().ty(Type::P).line_height(gpui::relative(popup::LINE)).text_color(c(t.text())).min_w_0().overflow_hidden().text_ellipsis().child(perm.label()))
                .children(sub.map(|s| div().ty(Type::Details).line_height(gpui::relative(popup::LINE)).text_color(c(t.text_dim())).min_w_0().overflow_hidden().text_ellipsis().child(s)));
            list = list.child(
                div()
                    .id(("perm-row", n))
                    .relative()
                    .flex_none()
                    .mx(px(popup::PAD))
                    .h(px(row_h))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(popup::RADIUS - popup::PAD))
                    .active(|d| d.bg(c(popup::muted(t))))
                    .child(div().flex_none().size(px(popup::PERM_GLYPH)).child(popup::glyph_at(popup::perm_glyph(*perm, grant.is_on()), c(t.text()), popup::PERM_GLYPH)))
                    .child(text)
                    .child(self.toggle_view(&format!("perm-{}-{perm:?}", m.id.0), grant.is_on()))
                    .child(hit),
            );
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.menu_scroll(m, list, cx))
            .child(
                div()
                    .flex_none()
                    .h(px(popup::perm_footer_height(fs, width)))
                    .px(px(popup::INSET))
                    .flex()
                    .items_center()
                    .ty(Type::Details)
                    .text_color(c(t.text_dim()))
                    // The hint wraps to at most two lines (the footer grows to
                    // hold them at large font scales), ellipsizing only past that.
                    .child(div().flex_1().min_w_0().overflow_hidden().line_clamp(popup::perm_footer_lines(fs, width)).text_ellipsis().child(popup::FOOTER_TEXT)),
            )
    }
}

/// Static wordmark (mockup "Phase 4 — Pixel shell"): Shrikhand, a top
/// layer in the text colour over three hard 3 px steps (surface, accent,
/// deep accent), all from the wallpaper theme.
/// A popup glyph drawn at `size` dp (popup::glyph is fixed at GLYPH).
/// Trailing control of a settings row.
enum SetTrail {
    Switch(bool),
    Value(String),
    Chevron,
}

/// A Lowdown glyph's stroke icon (None for the calendar dots, which are drawn as dots).
fn lead_glyph(g: tang_core::lowdown::Glyph) -> Option<popup::Glyph> {
    use tang_core::lowdown::Glyph as G;
    Some(match g {
        G::Calendar | G::AllDay => popup::Glyph::Calendar,
        G::Alarm => popup::Glyph::Alarm,
        G::Battery => popup::Glyph::Battery,
        G::Weather(w) => popup::weather_glyph(w),
        G::Feed => popup::Glyph::Feed,
        G::Dot(_) | G::Dots(..) => return None,
    })
}

fn glyph_px(size: f32, g: popup::Glyph, color: gpui::Rgba) -> impl IntoElement {
    popup::glyph_at(g, color, size)
}

/// Space between the wordmark widget's box and the lowdown (Design, Phase 6).


/// Shrikhand ink in a 1.2 em line box (hhea 1026 / −432 per 1000): the cap
/// top sits 0.231 em below the box top, the "g" bottom 1.097 em below.
const WM_INK_TOP_EM: f32 = 0.231;
const WM_INK_EM: f32 = 1.097 - WM_INK_TOP_EM;

pub(crate) fn wordmark(t: &tang_theme::Theme, h: f32, text: &str, width: f32) -> AnyElement {
    wordmark_ex(t, h, text, width, None, false)
}

/// The wordmark, with `field` (the live edit field) as its top layer.
/// `raised`: the home wordmark, whose letters the renderer raises from a
/// distance field (wordmark_field) instead of the stacked text layers.
pub(crate) fn wordmark_ex(t: &tang_theme::Theme, h: f32, text: &str, width: f32, field: Option<AnyElement>, raised: bool) -> AnyElement {
    // The widget's size (1, 2, 3 rows) picks the font size; the text never
    // shrinks to fit. It wraps at the width and whole lines that don't fit
    // the height are hidden (user decision 2026-11-26: "fixed size, clip").
    // Shrikhand's ink (cap top 0.666 em above the baseline, "g" 0.200 em
    // below) is taller than the 1.2 em line box minus its negative leading,
    // and the layers add 3 steps below: fit and centre the ink, not the line.
    let step_for = |s: f32| if s >= 64.0 { 4.0 } else { 2.0 };
    let fit_h = |s: f32| (h - 3.0 * step_for(s) - 8.0).max(16.0) / WM_INK_EM;
    let mut size = lay::snap_size((84.0 * h / 96.0).clamp(16.0, 128.0));
    if size > fit_h(size) {
        size = lay::snap_size(fit_h(size).clamp(16.0, 128.0));
    }
    // The longest word must fit the wrap width (layers reserve 3 steps on the right).
    // The edit caret is not a letter: tapping to edit must not shrink the text.
    let longest = text.split_whitespace().map(shrikhand_em).fold(0.0f32, f32::max).max(0.5) + SHRIKHAND_OVERHANG_EM;
    let wrap_for = |s: f32| (width - 48.0 - 3.0 * step_for(s)).max(48.0);
    if size * longest > wrap_for(size) {
        size = lay::snap_size((wrap_for(size) / longest).clamp(16.0, 128.0));
        // snap_size may round up: step down until the word really fits.
        while size > 16.0 && size * longest > wrap_for(size) {
            size = lay::snap_size(size - 1.0);
        }
    }
    let step = step_for(size);
    let line_h = size * 1.2;
    // Whole lines that fit: k lines of ink span (k − 1)·line_h + ink.
    let room = h - 3.0 * step - 8.0 - WM_INK_EM * size;
    let max_lines = ((room / line_h).floor().max(0.0) as usize) + 1;
    // The text sits 24 dp in with up to 12 dp of layer offset.
    let wrap_w = wrap_for(size);
    let lines = wordmark_lines(text, size, wrap_w).clamp(1, max_lines);
    // Line-box top so the shown lines' ink (plus the layer drop) sits centred.
    let ink = (lines - 1) as f32 * line_h + WM_INK_EM * size;
    let line_top = (h - (ink + 3.0 * step)) / 2.0 - WM_INK_TOP_EM * size;
    // Bottom → top: accent, second accent, muted, text (Phase 6 spec).
    let muted = popup::muted(t);
    let (fill, halo) = tang_ui::wall_text_pair(t.text(), t.bg());
    let paper = tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed);
    let layers: Vec<(f32, tang_theme::Rgb)> = if paper {
        // v2 design: one flat layer in the ink colour; the shadow is drawn below.
        vec![(0.0, t.bg())]
    } else {
        vec![(3.0 * step, t.accent()), (2.0 * step, t.highlight()), (step, muted), (0.0, fill)]
    };
    let mut stack = div().relative().h(px(h)).w_full().overflow_hidden();
    let layer = |off: f32, dx: f32, dy: f32, col: tang_theme::Rgb| {
        div()
            .absolute()
            .left(px(24.0 + off + dx))
            .top(px(line_top + off + dy))
            .w(px(wrap_w))
            .font_family("Shrikhand")
            .text_size(tang_ui::rem(size / tang_ui::font_scale()))
            .line_height(px(line_h))
            .text_color(c(col))
            .line_clamp(lines)
    };
    // Legibility on any wallpaper region: one halo (theme `bg`) behind the
    // whole layered stack, so the outline of the wordmark always meets 4.5:1.
    if paper && raised {
        *wordmark_field::SPEC.lock().unwrap() = Some(wordmark_field::Spec { text: text.to_string(), size, left: 24.0, line_top, line_h, wrap_w, lines });
        // Editing: the field's text sits on the raised letters.
        if let Some(f) = field {
            stack = stack.child(layer(0.0, 0.0, 0.0, fill).text_color(ca(t.text(), 0x60)).child(f));
        }
        return stack.into_any_element();
    }
    if paper {
        // v2 design: the letters are a Key in the shape of the text. A 4 dp
        // paper ridge round each letter carries the raised pair (shadow away
        // from the room light, highlight toward it); inside, the letter is a
        // cup: darker under its lit wall, paper across the floor.
        let paper_c = t.bg();
        let (sx, sy) = emboss_proto::shadow_offset(4.0);
        for i in 0..16 {
            let th = i as f32 * std::f32::consts::TAU / 16.0;
            for (r, a) in [(6.0f32, 0x07u8), (4.0, 0x0a)] {
                stack = stack.child(layer(0.0, sx + r * th.cos(), sy + r * th.sin(), fill).text_color(ca(t.text(), a)).child(text.to_string()));
            }
            // Highlight as soft as the shadow (same two faint rings), like the other bumps.
            for (r, a) in [(6.0f32, 0x0cu32), (4.0, 0x12)] {
                stack = stack.child(layer(0.0, -sx + r * th.cos(), -sy + r * th.sin(), fill).text_color(gpui::rgba(0xffffff00 | a)).child(text.to_string()));
            }
        }
        for i in 0..16 {
            let th = i as f32 * std::f32::consts::TAU / 16.0;
            for r in [4.0f32, 2.0] {
                stack = stack.child(layer(0.0, r * th.cos(), r * th.sin(), paper_c).child(text.to_string()));
            }
        }
        // The cup: the letter shaded, then paper shifted 2 dp away from the light.
        stack = stack.child(layer(0.0, 0.0, 0.0, paper_c).child(text.to_string()));
        stack = stack.child(layer(0.0, 0.0, 0.0, fill).text_color(ca(t.text(), 0x30)).child(text.to_string()));
        } else {
        for &(off, _) in &layers {
            for (dx, dy) in tang_ui::HALO_OFFSETS {
                stack = stack.child(layer(off, dx, dy, halo).child(text.to_string()));
            }
        }
    }
    let mut field = field;
    let cup = if paper { emboss_proto::shadow_offset(2.0) } else { (0.0, 0.0) };
    for (off, col) in layers {
        stack = match (off == 0.0, field.take()) {
            // Editing: the top layer is the field (same font, size, wrap).
            (true, Some(f)) => stack.child(layer(off, cup.0, cup.1, col).child(f)),
            (_, f) => {
                field = f;
                stack.child(layer(off, cup.0, cup.1, col).child(text.to_string()))
            }
        };
    }
    stack.into_any_element()
}

/// Shrikhand advance widths (per 1000 em) for ASCII 32..=126, read from
/// assets/fonts/Shrikhand-Regular.ttf (hmtx). Other characters use 0.9 em.
const SHRIKHAND_ADV: [u16; 95] = [200, 361, 426, 584, 655, 1316, 819, 259, 473, 517, 414, 657, 291, 569, 297, 450, 711, 452, 710, 722, 786, 676, 723, 650, 720, 735, 353, 353, 690, 700, 690, 682, 1065, 698, 761, 692, 772, 671, 631, 757, 834, 404, 590, 787, 651, 1035, 727, 733, 683, 733, 759, 689, 759, 788, 733, 1144, 809, 789, 734, 522, 552, 523, 615, 869, 258, 654, 677, 542, 655, 560, 416, 635, 710, 366, 335, 699, 366, 1048, 716, 656, 691, 682, 579, 593, 430, 686, 599, 927, 598, 620, 662, 495, 439, 495, 532];
/// Most ink any Shrikhand glyph draws past its advance (the "g" tail etc.).
const SHRIKHAND_OVERHANG_EM: f32 = 0.21;

/// Width of `word` in em, from the font's real advances.
fn shrikhand_em(word: &str) -> f32 {
    word.chars()
        .map(|ch| match ch as u32 {
            c @ 32..=126 => SHRIKHAND_ADV[(c - 32) as usize] as f32 / 1000.0,
            _ => 0.9,
        })
        .sum()
}

/// Wrapped line count (greedy, by word, measured advances) for centring and
/// clamping. A word wider than the line breaks across lines.
fn wordmark_lines(text: &str, size: f32, wrap_w: f32) -> usize {
    let line_em = (wrap_w / size - SHRIKHAND_OVERHANG_EM).max(0.5);
    let space = SHRIKHAND_ADV[0] as f32 / 1000.0;
    let (mut lines, mut used) = (1usize, 0.0f32);
    for word in text.split_whitespace() {
        let mut w = shrikhand_em(word);
        let need = if used == 0.0 { w } else { used + space + w };
        if need <= line_em {
            used = need;
            continue;
        }
        if used > 0.0 {
            lines += 1;
        }
        while w > line_em {
            lines += 1;
            w -= line_em;
        }
        used = w;
    }
    lines
}

/// Letter tiles follow the icon shape: the setting's value, or the system
/// adaptive-icon mask for "System" (0).
fn apply_tile_shape(shape: u8) {
    let corners = tang_theme::bundle::IconShape::from_index(shape).corners(1.0);
    tang_ui::set_icon_shape(match corners {
        Some(corners) => tang_ui::IconShape { corners },
        None => tang_ui::IconShape::round(actions::system_icon_corner()),
    });
}


impl LauncherView {
    /// Icon of `id` masked in `shape`, for a workspace card: the shared icon
    /// when `shape` is the one on screen, else a card copy (requested once).
    pub(super) fn card_icon(&self, id: &AppId, shape: u8) -> Option<Arc<RenderImage>> {
        if shape == self.layout.home.icon_shape {
            return self.icons.get(id).map(|(_, r)| r.clone());
        }
        let mut m = self.card_icons.borrow_mut();
        if let Some(r) = m.get(&(id.clone(), shape)) {
            return r.clone();
        }
        m.insert((id.clone(), shape), None);
        if let Some(&i) = self.by_id.get(id) {
            let px = (self.icon_px / 2).max(24);
            self.worker.request([IconKey::new(&self.raw[i], px).with_shape(shape)], false);
        }
        None
    }
}

fn to_render_image(mut icon: IconRgba) -> Option<Arc<RenderImage>> {
    // Icons are sRGB bitmaps; on a P3-tagged surface re-encode them so they
    // are not shown over-saturated.
    if tang_theme::output_gamut() == Gamut::DisplayP3 {
        tang_theme::srgb8_to_p3_in_place(&mut icon.bgra, true);
    }
    let buf = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(icon.w, icon.h, icon.bgra)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])))
}

/// `el` laid out on its own inside a box whose size the caller sets: the box is
/// one plain node to the layout around it, which otherwise measures the whole
/// subtree again at every level above (most of a feed frame, 2027-01-01).
pub(crate) fn boxed(el: AnyElement) -> gpui::Canvas<AnyElement> {
    let mut el = div().size_full().flex().flex_col().child(el).into_any_element();
    canvas(move |b, window, cx| {
        el.prepaint_as_root(b.origin, b.size.map(gpui::AvailableSpace::Definite), window, cx);
        el
    }, |_, mut el, window, cx| el.paint(window, cx))
}

impl LauncherView {
    /// Hand the renderer the raised paper and the glass of the frame just painted.
    /// At the end of the paint, so the shapes sit where the text and icons on them
    /// do: done before it, they trailed a moving sheet or list by one frame.
    fn sync_paper(&mut self, window: &mut Window) {
        if !emboss_proto::on() { return }
        // The tiles this paint recorded (the next render takes them for everything else).
        self.icon_anchor = self.icon_bounds.borrow().clone();
        self.icon_clip_anchor = self.icon_clip.borrow().clone();
        self.drawer_anchor_from = self.drawer_tiles_from.get();
        if emboss_proto::on() {
            // Only while home itself is the screen showing: a sheet, menu, drawer
            // or folder over it hides the tiles, so the sheet's shapes go too.
            let glass = self.glass_menus();
            // Something floats over home: its glass goes over the bumps, which stay as they were.
            let floats = glass && (self.menu.is_some() || self.fx.folder_menu.mounted() || self.fx.shape_picker.mounted() || self.fx.home_menu.mounted() || self.fx.widget_menu.mounted()
                || self.fx.lowdown_menu.mounted() || self.fx.day_sheet.mounted() || self.fx.weather_details.mounted() || self.fx.weather_sheet.mounted() || self.fx.calendars.mounted()
                || self.fx.icon_picker.mounted() || self.fx.pin.mounted() || self.fx.folder_remove.mounted() || self.fx.config_import.mounted() || self.preview.is_some() || self.fx.widget_edit.mounted());
            let covered = self.page_over()
                || (!glass && (self.shape_picker || self.menu.is_some() || self.folder_menu.is_some() || self.preview.is_some()))
                || (!glass && self.widget_edit.is_some())
                // Menus over home: the keys' gloss is drawn over the UI and would shine through
                // opaque cards. Glass menus are drawn by the renderer over the bumps instead.
                || ((self.home_menu.is_some() || self.lowdown_menu.is_some()) && !self.glass_menus())
                || self.drawer_open();
            // The recordings screen over home raises its own paper (and clears home's).
            let rec_over = self.page_over() && glass;
            // An open folder sits on top: home keeps its raised tiles (the ones
            // from just before it opened; a11y then lists the folder's apps).
            let (mut u, mut o) = if covered {
                (Vec::new(), Vec::new())
            } else if self.folder_open.is_some() || floats {
                self.home_tiles_cache.borrow().clone()
            } else {
                let t = self.a11y_tiles();
                *self.home_tiles_cache.borrow_mut() = t.clone();
                t
            };
            if let Some([x, y, w, h]) = self.cmd_rect.get().filter(|_| (!covered && !self.special_page_shown()) || (self.drawer_open() && !self.settings_open)) {
                use tang_ui::pill::{RESERVED_ABOVE as RA, RESERVED_BELOW as RB, RESERVED_LEFT as RL, RESERVED_RIGHT as RR};
                o.retain(|n| !n.text.starts_with("Command bar"));
                o.push(tang_core::a11y::Node { key: "cmd".into(), rect: [x - RL, y - RA, w + RL + RR, h + RA + RB], role: tang_core::a11y::Role::EditText, text: "Command bar".into(), flags: 0 });
            }
            // Folders: their a11y node is the whole cell, so hand the shader
            // each painted folder's face box instead.
            let painted = std::mem::take(&mut *self.folder_faces_painted.borrow_mut());
            let dock_b = self.dock_painted.take().filter(|_| !covered);
            let label_b = self.folder_label_painted.take().filter(|_| self.folder_open.is_some());
            for (id, (b, d)) in painted.iter().enumerate().filter(|_| !covered) {
                u.push(tang_core::a11y::Node { key: format!("{}/{id}", if *d { "dock-face" } else { "folder-face" }), rect: [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)], role: tang_core::a11y::Role::Button, text: String::new(), flags: 0 });
            }
            // Open folder: a glass palette behind its ring of icons, growing in.
            let lobes: Vec<[f32; 6]> = (|| {
                let (_, slots, first) = self.folder_ring_now()?;
                let m = self.folder_motion.as_ref()?;
                let f = self.layout.folder(&m.id)?;
                let face = self.folder_faces.borrow().get(&m.id).copied();
                let icon = face.map_or(48.0, |b| f32::from(b.size.width)).clamp(40.0, 64.0);
                let n = f.apps.len().saturating_sub(first).min(slots.len());
                let k = (m.opened_at.elapsed().as_secs_f32() / 0.3).clamp(0.0, 1.0);
                let k = 1.0 - (1.0 - k).powi(3);
                if k < 1.0 { window.request_animation_frame(); }
                // One arc per ring: centre, radius, half thickness, mid angle, half span.
                let (c, _, _) = self.folder_ring_now()?;
                let mut arcs = Vec::new();
                for ring in 0..4u8 {
                    let on: Vec<_> = slots.iter().take(n).filter(|s| s.ring == ring).collect();
                    if on.is_empty() { continue; }
                    let r = on.iter().map(|s| ((s.pos.x - c.x).powi(2) + (s.pos.y - c.y).powi(2)).sqrt()).sum::<f32>() / on.len() as f32;
                    let (sx, sy) = on.iter().fold((0.0f32, 0.0f32), |a, s| (a.0 + s.theta.sin(), a.1 + s.theta.cos()));
                    let mid = sx.atan2(sy);
                    let half = on.iter().map(|s| { let d = (s.theta - mid + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI; d.abs() }).fold(0.0f32, f32::max);
                    // Half thickness: an icon's half-diagonal (square corners stay inside) plus 10 dp of glass.
                    arcs.push([c.x, c.y, r, (icon * 0.71 + 10.0) * k, mid, half * k]);
                }
                Some(arcs)
            })().unwrap_or_default();
            *self.palette_lobes.borrow_mut() = lobes.clone();
            let drawer_glass: Vec<[f32; 6]> = { let g = std::mem::take(&mut *self.drawer_glass.borrow_mut()); let hg = std::mem::take(&mut *self.home_glass.borrow_mut()); if self.drawer_open() && !rec_over { let mut g = g; if floats { g.extend(hg) } g } else if !covered || rec_over { hg } else { Vec::new() } };
            // The home wordmark's letters: a distance field the paper pass raises like a card.
            // Paper cards: the lowdown, plus whatever the showing page painted (feed stories, keys).
            let paper_cards: Vec<emboss_proto::PaperCard> = {
                let mut v = std::mem::take(&mut *self.paper_cards.borrow_mut());
                // Pills: trimmed to the well they ride in (r < 0), inset 6 dp.
                for p in std::mem::take(&mut *self.paper_pills.borrow_mut()) {
                    let Some(wl) = v.iter().find(|c| c[4] < 0.0 && p[0] < c[0] + c[2] && p[0] + p[2] > c[0] && p[1] + p[3] * 0.5 > c[1] && p[1] + p[3] * 0.5 < c[1] + c[3]).copied() else { continue };
                    let (x0, x1) = (p[0].max(wl[0] + 6.0), (p[0] + p[2]).min(wl[0] + wl[2] - 6.0));
                    if x1 - x0 > 1.0 {
                        let mut c = emboss_proto::card([x0, p[1], x1 - x0, p[3], p[3] * 0.5]);
                        // Its slope lands on the well's floor, inside the walls.
                        let room = (p[1] - wl[1]).min(wl[1] + wl[3] - p[1] - p[3]).clamp(3.0, 10.0);
                        c[7] = 10.0 / room;
                        v.push(c);
                    }
                }
                if covered && !rec_over { v.clear(); }
                let bars = std::mem::take(&mut *self.drawer_bumps.borrow_mut());
                if self.drawer_open() && !rec_over { v.extend(bars); }
                tang_ui::skin::settle(&mut v);
                if let Some(b) = self.lowdown_painted.take().filter(|_| !covered) { v.push(emboss_proto::card([f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height), 24.0])); }
                v
            };
            // The word rides its page: at rest on the grid page, or beside a
            // special page (feed…) only while a swipe shows that grid page.
            let (word_r, word_dx) = {
                let vw = f32::from(window.viewport_size().width);
                let off = self.page_offset_px(vw);
                let is_word = |id: i32| self.layout.widgets.iter().any(|w| w.id == id && w.provider == "tang:wordmark");
                if self.special_page_shown() {
                    match self.neighbour_widget_rects(vw, true).into_iter().find(|(id, _, _)| is_word(*id)) {
                        Some((_, _, r)) if off != 0.0 => { let bx = r[0].rem_euclid(vw); (Some([bx, r[1], r[2], r[3]]), r[0] - bx + off) }
                        _ => (None, 0.0),
                    }
                } else {
                    (self.widget_rects.iter().find(|(id, _)| is_word(*id)).map(|(_, r)| *r), off)
                }
            };
            let vs = window.viewport_size();
            gpui_wgpu::emboss::set_swell(self.page_swell(f32::from(vs.width), window.scale_factor()));
            wordmark_field::shift(word_dx, window.scale_factor());
            wordmark_field::update((!covered && emboss_proto::on()).then_some(word_r).flatten(), window.scale_factor());
            // Over the drawer and an open folder a frame costs too much to draw one just for the light.
            if emboss_proto::glide() && !self.drawer_open() && self.folder_open.is_none() { window.request_animation_frame(); }
            if emboss_proto::update(&u, &o, &drawer_glass, dock_b.map(|b| [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)]), &lobes, label_b.map(|b| [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)]), &paper_cards, None, window.scale_factor(), self.themes.active().bg(), self.themes.active().text(), { let b = window.viewport_size(); f32::from(b.width) * window.scale_factor() }, { let b = window.viewport_size(); f32::from(b.height) * window.scale_factor() }) { window.request_animation_frame(); }
        }
    }
}

/// See `LauncherView::hits`. Cleared by `find_changed`.
#[derive(Default)]
struct FindMemo {
    rev: u64,
    /// The apps prepared for searching.
    index: std::cell::OnceCell<tang_core::search::Index>,
    /// (minute, text, results) of the last few searches.
    hits: std::cell::RefCell<Vec<(u64, String, Vec<AnyHit>)>>,
}

type HomeArgs = (f32, f32, (f32, f32));

/// See `LauncherView::home_layer`.
#[derive(Default)]
struct HomeKept {
    layer: Option<gpui::Entity<HomeLayer>>,
    /// Something home shows may have changed since it was drawn.
    stale: bool,
    /// An icon on home was mid-moment when it was last built.
    moving: bool,
    /// What the kept drawing was made from and when; None: nothing kept.
    made: Option<(u64, Instant)>,
}

/// Home in a view of its own, so that gpui can draw it again without building it.
struct HomeLayer {
    of: gpui::WeakEntity<LauncherView>,
    args: HomeArgs,
    /// Built by the launcher's render; empty when the last drawing is to be reused.
    slot: Option<AnyElement>,
}

impl Render for HomeLayer {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let args = self.args;
        // (Empty although gpui can't reuse it: the window resized, or something
        // on home asked for a frame.)
        let el = self.slot.take().or_else(|| self.of.update(cx, |v, cx| v.home_build(args, cx)).ok()).unwrap_or_else(|| div().into_any_element());
        // The same box whether gpui lays this out in home's flow or (kept) by itself.
        div().size_full().flex().flex_col().child(el)
    }
}

/// A full-window marker for the renderer's fade (`emboss::FADE_FROM`).
fn fade_mark([h, s, l]: [f32; 3]) -> impl IntoElement {
    canvas(|_, _, _| {}, move |_, _, window, _| {
        let all = gpui::Bounds::new(gpui::point(px(0.0), px(0.0)), window.viewport_size());
        // (A clear background would have gpui paint the edges only.)
        window.paint_quad(gpui::quad(all, px(0.0), gpui::hsla(0.0, 0.0, 0.0, 0.004), px(1.0), gpui::Hsla { h, s, l, a: 0.0 }, gpui::BorderStyle::default()));
    }).absolute().size_0()
}

impl LauncherView {
    fn home_build(&mut self, (vw, avail, at): HomeArgs, cx: &mut Context<Self>) -> AnyElement {
        let before = self.icons_moving.replace(false);
        let el = self.home_view(vw, avail, at, cx);
        self.home_kept.moving = self.icons_moving.get();
        if before { self.icons_moving.set(true) }
        el
    }

    /// TalkBack reads the tiles' places from each paint. (Desktop runs always have it
    /// on for their scripts; TANG_KEEP tests without.)
    fn places_read(&self) -> bool {
        static KEEP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        self.a11y.on() && !*KEEP.get_or_init(|| cfg!(not(target_os = "android")) && std::env::var_os("TANG_KEEP").is_some())
    }

    /// Nothing but the drawer moves over home. Drags read the tiles' places too.
    fn home_keepable(&self, vw: f32) -> bool {
        static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        !*OFF.get_or_init(|| std::env::var_os("TANG_NO_KEEP").is_some())
            && !self.places_read() && self.page_offset_px(vw) == 0.0 && self.slide_progress().is_none()
            && self.drag.is_none() && self.wdrag.is_none() && self.widget_edit.is_none() && self.menu.is_none() && self.folder_motion.is_none()
            && !self.editing_wordmark && self.folder_rename.is_none() && !self.page_over()
            && self.welcome.at.is_none() && !self.welcome.posed
    }

    /// The home page. With `keep` (the drawer slides over it) the last drawing is
    /// reused until something on home changes; otherwise built as ever.
    fn home_layer(&mut self, args: HomeArgs, keep: bool, cx: &mut Context<Self>) -> AnyElement {
        let sig = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            ([args.0, args.1, args.2.0, args.2.1, tang_ui::font_scale()].map(f32::to_bits), self.theme_gen, self.icons.len(), self.apps.len(), self.current_ws(), now() / 60).hash(&mut h);
            h.finish()
        };
        let stale = std::mem::take(&mut self.home_kept.stale) || self.home_kept.moving;
        // (An age limit as well: weather and the like land without an event.)
        let reuse = keep && !stale && self.home_kept.made.is_some_and(|(s, at)| s == sig && at.elapsed() < Duration::from_millis(400));
        // Test builds: build it anyway, and have the renderer compare (logs "keep-check").
        static CHECK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let check = reuse && *CHECK.get_or_init(|| cfg!(not(target_os = "android")) && std::env::var_os("TANG_KEEP_CHECK").is_some());
        if check { gpui_wgpu::emboss::SAME_AS_LAST.store(true, std::sync::atomic::Ordering::Relaxed); }
        let reuse = reuse && !check;
        let slot = if reuse { None } else { Some(self.home_build(args, cx)) };
        // (A change that animates in looks the same on its first frame.)
        if check && self.home_kept.moving { log::error!("keep-check: MISSED home update, something started to move"); }
        let of = cx.entity().downgrade();
        let layer = self.home_kept.layer.get_or_insert_with(|| cx.new(|_| HomeLayer { of, args, slot: None })).clone();
        layer.update(cx, |l, _| { l.args = args; l.slot = slot; });
        // gpui keeps a drawing only from a cached element, and builds a cached one
        // only when it has none: a change is drawn plain once, then kept anew.
        let cached = keep && (reuse || self.home_kept.made.is_none());
        self.home_kept.made = if reuse { self.home_kept.made } else if cached && !self.home_kept.moving { Some((sig, Instant::now())) } else { None };
        if cached { layer.cached(gpui::StyleRefinement::default().size_full()).into_any_element() } else { layer.into_any_element() }
    }
}

impl Render for LauncherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _trace = actions::trace("tang render");
        {
            // `files/gputime`: log frame timing (tag=gpu).
            static TIMED: std::sync::Once = std::sync::Once::new();
            TIMED.call_once(|| gpui_wgpu::prof::set_on(actions::files_dir().join("gputime").exists()));
            gpui_wgpu::prof::ui_start();
        }
        // v2 materials for the shared pieces; safe mode stays flat.
        tang_ui::skin::install((self.glass_menus() && !self.safe_mode).then(|| tang_ui::skin::Sinks {
            glass: self.home_glass.clone(),
            paper: self.paper_cards.clone(),
            drawer: self.drawer_bumps.clone(),
            mark: gpui_wgpu::emboss::FLOAT_MARK,
        }));
        #[cfg(target_os = "android")]
        {
            // Start-time KPI (Phase 8): uptime ms of the first render; Tang's own
            // start = this minus TangStart "class at uptime" (both CLOCK_MONOTONIC).
            static FIRST: std::sync::Once = std::sync::Once::new();
            FIRST.call_once(|| {
                let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
                unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
                log::info!("TangStart first render at uptime {}", ts.tv_sec as i64 * 1000 + ts.tv_nsec as i64 / 1_000_000);
            });
        }
        tang_android_bridge::theme::set_article_awake(feed_view::ARTICLE_SHOWN.swap(false, std::sync::atomic::Ordering::Relaxed));
        let _render_t = tang_feed::flog::render_begin();
        let kt_on = tang_android_bridge::keytrace::ON;
        if kt_on { tang_android_bridge::keytrace::mark("render", format_args!("q={:?} drawer={:.2}", self.search.text(), self.drawer.pos)); }
        // Icon motion: drawer icons pop in when it opens; keep frames coming while
        // any icon is mid-moment (set by the previous frame's tiles).
        let drawer_open = self.drawer.target >= 1.0;
        if drawer_open && !self.drawer_was_open {
            self.drawer_opened_at = Some(Instant::now());
        }
        self.drawer_was_open = drawer_open;
        // Out of sight the grid changes at once: clearing a search as the drawer
        // closes must not shuffle every app into place the next time it opens.
        if !self.drawer_open() { self.drawer_flip.reset() }
        if self.icons_moving.replace(false) {
            window.request_animation_frame();
        }
        // Rem sizing: 1 rem = 16 dp × the system font scale.
        window.set_rem_size(tang_ui::rem_size());
        let scale = window.scale_factor();
        if self.icon_px == 0 {
            self.icon_px = (ICON_MAX * scale).round() as u32;
            self.rebuild(false);
        }
        if self.commit_theme_stage(true) {
            self.save_if_dirty(cx);
            window.request_animation_frame();
        }
        self.sync_icon_style();
        if tang_theme::output_gamut() == Gamut::DisplayP3 && gpui_mobile::display_p3_state() == Some(false) {
            // Surface could not be tagged P3: re-encode everything as sRGB.
            log::warn!("display gamut: falling back to srgb");
            tang_theme::set_output_gamut(Gamut::Srgb);
            // Wallpaper palette chroma depends on the gamut (key includes it).
            self.refresh_wallpaper();
            self.icons.clear();
            self.card_icons.borrow_mut().clear();
        self.card_icons.borrow_mut().clear();
            self.last_icon_query = None;
            // Re-request home/dock/folder icons (as icon_shape/style do).
            self.rebuild(false);
            cx.notify();
        } else if tang_theme::output_gamut() == Gamut::Srgb && gpui_mobile::display_p3_state() == Some(true) {
            // A later surface accepted Display-P3 (state is only 1 while requested).
            log::info!("display gamut: surface tagged P3 again, re-encoding");
            tang_theme::set_output_gamut(Gamut::DisplayP3);
            // Wallpaper palette chroma depends on the gamut (key includes it).
            self.refresh_wallpaper();
            self.icons.clear();
            self.card_icons.borrow_mut().clear();
        self.card_icons.borrow_mut().clear();
            self.last_icon_query = None;
            // Re-request home/dock/folder icons (as icon_shape/style do).
            self.rebuild(false);
            cx.notify();
        }
        if self.fling == 0.0 {
            let (slop, fling, lp) = actions::view_config();
            self.fling = (fling as f32 / scale).max(50.0);
            {
                use gpui_mobile::android::platform::{VIEW_CONFIG_LONG_PRESS_MS, VIEW_CONFIG_MIN_FLING, VIEW_CONFIG_TOUCH_SLOP};
                use std::sync::atomic::Ordering::Relaxed;
                // GPUI's recogniser then uses the device's long-press timeout,
                // touch slop and fling threshold (vendored gpui-mobile patch).
                if lp > 0 {
                    self.long_press_ms = lp as u32;
                    VIEW_CONFIG_LONG_PRESS_MS.store(lp as u32, Relaxed);
                }
                if slop > 0 {
                    self.touch_slop = slop as f32 / scale;
                    VIEW_CONFIG_TOUCH_SLOP.store((slop as f32 / scale).to_bits(), Relaxed);
                }
                VIEW_CONFIG_MIN_FLING.store(self.fling.to_bits(), Relaxed);
                log::info!("view config: slop {slop}px, long press {lp} ms");
            }
            self.gesture_bottom = actions::gesture_insets().0 as f32 / scale;
            log::info!("view config: fling {:.0} dp/s, gesture inset {:.0} dp", self.fling, self.gesture_bottom);
        }
        let now_t = Instant::now();
        // tang-motion frame clock: dt from the choreographer vsync time and
        // the measured refresh interval (any rate the display picks), capped
        // only at 250 ms so a hitch catches up instead of slowing motion down.
        self.clock.begin_frame(frame_stamp());
        let dt = self.clock.dt();
        if self.sheet.is_none() && !self.drawer.settled() {
            self.drawer.step(dt, self.motion_k(cx));
            self.clock.report(1);
        }
        let page_busy = self.page_tick(dt, self.motion_k(cx));
        if page_busy {
            self.clock.report(1);
        }
        let k_now = self.motion_k(cx);
        self.welcome_k.set(k_now);
        if self.folder_tick(dt, k_now) {
            self.clock.report(1);
        }
        // The welcome ends once its last (capped) row has landed.
        if let Some(at) = self.welcome.at {
            let last = tang_ui::stagger(at, tang_ui::icon::motion::STAGGER_CAP);
            if now_t > last && !tang_ui::welcome_curve(now_t, last, k_now).3 {
                self.welcome.at = None;
                self.welcome.posed = false;
            } else {
                self.clock.report(1);
            }
        }
        let moving = self.motion_frame(tang_ui::pill::reduce_motion());
        self.clock.report(moving);
        // One frame request for everything the clock drives; none when idle.
        // (Debug builds log `tag=motion … dropped= p95= p99=` per burst.)
        if self.clock.end_frame() {
            window.request_animation_frame();
        }
        if !self.drawer_open() {
            self.drawer_icons_requested = false;
        }
        // Pixel opens the drawer at the top every time: hold the grid there
        // while closed and while it is opening (pan or spring), so a pan's
        // steps or fling momentum landing on the grid can't scroll it.
        let opening = self.drawer.target >= 1.0 && self.drawer.pos < 0.999 || self.sheet.as_ref().is_some_and(|t| t.base < 0.5);
        if !self.drawer_open() || opening {
            self.drawer_scroll.set_offset(gpui::Point::default());
        }
        // Android honours at most 200 dp of edge exclusion: centre it on the
        // scrub (or the rail's middle) and resend when it moves.
        let rail_wanted = self.drawer.pos >= 0.999 && self.layout.home.rail;
        let (x, t0, b0) = self.rail;
        let mid = self.scrub.as_ref().map_or((t0 + b0) / 2.0, |s| s.start_y + s.accum);
        let band = ((mid - 100.0).max(t0), (mid + 100.0).min(b0));
        // Widget edit mode: keep Back's edge swipe off the resize handles.
        let edit_rect = self.widget_edit.as_ref().and_then(|ed| self.widget_rects.iter().find(|(id, _)| *id == ed.id)).map(|(_, r)| *r);
        let vw_now: f32 = window.viewport_size().width.into();
        let r = if rail_wanted {
            [(x * scale) as i32, (band.0 * scale) as i32, ((x + RAIL_W) * scale) as i32 + 4, (band.1 * scale) as i32]
        } else if let Some(er) = edit_rect {
            // Whole widget height (≤ 200 dp) along both edges it may touch.
            let (cy, half) = (er[1] + er[3] / 2.0, (er[3] / 2.0 + 24.0).min(100.0));
            [0, ((cy - half) * scale) as i32, (vw_now * scale) as i32, ((cy + half) * scale) as i32]
        } else {
            [0; 4]
        };
        let rail_wanted = rail_wanted || edit_rect.is_some();
        if rail_wanted != self.rail_excluded || (rail_wanted && r != self.rail_rect) {
            self.rail_excluded = rail_wanted;
            self.rail_rect = r;
            actions::set_gesture_exclusion(r);
        }
        if self.layout_dirty {
            self.layout_dirty = false;
            self.save_layout(cx);
        }
        self.preview_hold(window, cx);
        // App widget Views follow last frame's layout (one frame behind is invisible in practice).
        if (!(self.search.text().is_empty() && (!self.keyboard || self.editing_wordmark || self.folder_rename.is_some())) && !self.fx.home.mounted()) || self.safe_mode {
            // Home isn't drawn this frame: hide the widget Views (C23: not
            // while home is still fading out of the search swap; they fade with it).
            self.sync_widgets(scale, false, f32::from(window.viewport_size().width));
        }
        // Drag across workspaces: hold the icon over a bar chip ~400 ms.
        if let Some(pos) = self.drag.as_ref().filter(|d| d.lifted).map(|d| d.pos) {
            let chip = self.chip_bounds.borrow().iter().find(|(b, _)| b.contains(&pos)).map(|(_, i)| *i);
            let now_ms = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
            if let Some(i) = self.chip_hover.update(chip, self.current_ws(), now_ms) {
                self.switch_workspace(i);
            }
            if chip.is_some() {
                window.request_animation_frame();
            }
        }
        if self.folder_hover.as_ref().is_some_and(|(_, t)| t.elapsed() < Duration::from_millis(350)) {
            window.request_animation_frame();
        }
        if self.folder_drag_tick() {
            window.request_animation_frame();
        }
        // Icon reorder alarm (Launcher3 REORDER_TIMEOUT): fires once per cell.
        if let Some(since) = self.icon_reorder.as_ref().filter(|r| r.snap.is_none()).map(|r| r.since) {
            if since.elapsed() >= widget_drag::REORDER_TIMEOUT {
                self.icon_reorder_fire();
                if self.icon_reorder.as_ref().is_some_and(|r| r.snap.is_none()) {
                    // No solution: stop asking every frame.
                    self.icon_reorder = None;
                }
            } else {
                window.request_animation_frame();
            }
        }
        if let (Some((dir, since)), true) = (self.edge_hold, self.drag.as_ref().is_some_and(|d| d.lifted)) {
            // Launcher3 spring-loaded paging: first turn after
            // ENTER_SPRING_LOAD_HOVER_TIME, then one every 750 ms.
            if since.elapsed() >= widget_drag::PAGE_TURN_HOLD {
                self.flip_page(dir);
                self.edge_hold = Some((dir, Instant::now() + PAGE_TURN_REPEAT.saturating_sub(widget_drag::PAGE_TURN_HOLD)));
            }
            window.request_animation_frame();
        }
        if let (Some((dir, since)), true) = (self.edge_hold, self.wdrag.as_ref().is_some_and(|d| d.lifted)) {
            if since.elapsed() >= widget_drag::PAGE_TURN_HOLD {
                self.wdrag_flip(dir);
                self.edge_hold = Some((dir, Instant::now()));
            }
            window.request_animation_frame();
        }
        // Occupied candidate: the reorder applies once the finger rests.
        if let Some(at) = self.wdrag.as_ref().and_then(|d| d.reorder_at) {
            if at.elapsed() >= widget_drag::REORDER_TIMEOUT {
                self.wdrag_fire_reorder();
            }
            window.request_animation_frame();
        }
        if self.shake.as_ref().is_some_and(|s| s.done(Instant::now())) {
            self.shake = None; // motion: already at rest (150 ms return finished)
        } else if self.shake.is_some() {
            window.request_animation_frame();
        }
        // Edit-mode moves ride pans: the pan's end drops it (it backdates
        // `last`). Pans don't always deliver an end, so a long rest (well past
        // an aiming pause) is the fallback; never while held at an edge.
        if let Some(d) = self.wdrag.as_ref().filter(|d| d.pan.is_some()) {
            if self.edge_hold.is_none() && d.last.elapsed() >= WDRAG_PAN_REST {
                let (p, start) = (d.pos, d.pan.map(|x| x.0));
                self.widget_drag_end(Some(p), cx);
                // Momentum of the finished pan is ignored.
                if let Some(ed) = self.widget_edit.as_mut() {
                    ed.done = start;
                }
            } else {
                window.request_animation_frame();
            }
        }
        if let Some(ed) = &self.widget_edit {
            if ed.cand.is_some() {
                if ed.last.elapsed() >= Duration::from_millis(250) {
                    if let Some(ed) = self.widget_edit.as_mut() {
                        if let Some((_, start, _, _)) = ed.pan.take() {
                            ed.done = Some(start);
                        }
                    }
                    self.commit_edit();
                } else {
                    window.request_animation_frame();
                }
            }
        }
        // Slider pans don't reliably end with an Ended phase: apply the
        // pending value once the finger has rested for 250 ms.
        if let Some((key, val)) = self.slider_pending {
            if self.slider_last.elapsed() >= Duration::from_millis(250) {
                self.slider_pending = None;
                if let Some((_, sx, _)) = self.slider_drag.take() {
                    // Later events of this pan (momentum) must not restart it.
                    let _ = sx;
                    self.slider_done = self.slider_start;
                }
                self.apply_slider(key, val, cx);
            } else {
                window.request_animation_frame();
            }
        }
        self.tile_bounds.borrow_mut().clear();
        self.chip_bounds.borrow_mut().clear();
        self.icon_anchor = std::mem::take(&mut *self.icon_bounds.borrow_mut());
        self.icon_clip_anchor = std::mem::take(&mut *self.icon_clip.borrow_mut());
        // Last paint's split (None if the drawer wasn't painted settled).
        self.drawer_anchor_from = self.drawer_tiles_from.take();
        // TalkBack nodes (K): tiles from their anchors, the rest as marked last frame.
        let (under, mut over) = if self.a11y.on() { self.a11y_tiles() } else { Default::default() };
        // An open popup / menu covers the drawer and folder tiles too: only it
        // (and its scrim) stays reachable (10a uiautomator audit, Phase 8).
        if self.menu.is_some() { over.clear(); }
        if self.a11y.flush(under, over, window.scale_factor()) {
            window.request_animation_frame();
        }
        // (`sync_paper` raises this frame's shapes once everything has painted.)
        if emboss_proto::on() { gpui_wgpu::emboss::clear_topo(); }
        self.row_icon_anchor = std::mem::take(&mut *self.row_icons.borrow_mut());
        self.drain_ime(window, cx);
        // The drawer filters its own grid (drawer_entries); the command bar's
        // results sit under it, so don't search everything every frame
        // (2026-12-04 keytrace: ~2 ms of the first filter key's frame).
        // Only when it is fully open: a finger pan holds the drawer at rest
        // part-way (target = pos), which used to blank home results to
        // "Nothang matches" mid-swipe (2026-12-04 regression batch A).
        let hits = if self.sheet.is_none() && self.drawer.target >= 1.0 && self.drawer.settled() { Vec::new() } else { self.hits() };
        self.request_visible_icons(&hits);
        if self.config.search_on_home && self.keyboard && self.search.text().is_empty() && self.icon_px > 0 {
            let keys: Vec<IconKey> = self
                .frequent_ids()
                .iter()
                .filter(|id| !self.icons.contains_key(*id))
                .filter_map(|id| self.by_id.get(id).map(|&i| IconKey::new(&self.raw[i], self.icon_px)))
                .collect();
            if !keys.is_empty() {
                self.worker.request(keys, true);
            }
        }

        if self.safe_mode {
            // C31: safe mode fades in (P9); its exit is drawn over home below.
            let l = self.fx.safe.look(&self.fx.a, self.fx.ds());
            return tang_ui::enter::wrap(self.safe_view(window, cx), &l);
        }
        let ov_safe = (self.fx.safe.mounted()).then(|| {
            let l = self.fx.safe.look(&self.fx.a, self.fx.ds());
            tang_ui::enter::wrap(self.safe_view(window, cx).absolute().inset_0(), &l).child(div().id("fx-exit-cover").absolute().inset_0().occlude())
        });
        // Themed workspace switch: chrome colours cross-fade this frame.
        self.step_slide_theme();
        self.step_palette_lerp();
        self.sync_wallpaper_offsets();
        let t = self.themes.active().clone();
        // System bar icons follow the theme's light/dark mode.
        let light = t.palette.mode == tang_theme::Mode::Light;
        if self.light_bars != Some(light) {
            self.light_bars = Some(light);
            tang_android_bridge::theme::set_light_bars(light);
        }
        // The settings catalog is parsed on first use: not on the first key.
        static CATALOG: std::sync::Once = std::sync::Once::new();
        CATALOG.call_once(|| cx.background_executor().spawn(async { settings_catalog(); }).detach());
        // Insets: Java's listener, else gpui-mobile's view of the window.
        let [mut top, bottom, left, right, _] = self.insets.map(|v| v / scale);
        if top == 0.0 && bottom == 0.0 {
            if let Some(w) = gpui_mobile::android::jni::platform().and_then(|p| p.primary_window()) {
                top = w.safe_area_insets_logical().top;
            }
        }
        let bottom = self.bottom_inset(scale);
        // Re-read the animator scale when the pill gains focus and then at most
        // once a second while it stays focused: scales changed while Tang is in
        // the foreground otherwise go unseen until the next resume. A blinking
        // caret keeps frames coming, so it settles within a second of the
        // change. A failed bridge call keeps the last known value.
        let now = Instant::now();
        let due = !self.pill.focused || self.anim_checked.map_or(true, |t| now.duration_since(t) >= Duration::from_secs(1));
        if self.keyboard && due {
            self.anim_checked = Some(now);
            if let Some(s) = actions::animator_scale_checked() {
                if s.to_bits() != self.anim_scale.to_bits() || !self.pill.focused {
                    self.anim_scale = s;
                    popup::ANIM_SCALE.store(s.to_bits(), std::sync::atomic::Ordering::Relaxed);
                    sync_reduce_motion(s, cx);
                    cx.notify();
                }
            }
        }
        self.pill.focused = self.keyboard;

        // Results live strictly in [top inset, search box): min_h_0 lets the
        // flex item shrink below its content, and overflow scrolls (touch drags
        // arrive as scroll-wheel events with momentum) instead of running under
        // the status bar. When everything fits, rows hug the search box.
        let vh: f32 = window.viewport_size().height.into();
        // Re-anchor on the best hit whenever the query or the results area
        // changes (keyboard, rotation, menu), not only on a new query.
        let avail = vh - top - bottom - SEARCH_MB - SEARCH_H - SEARCH_MT;
        // Home is laid out without the keyboard: rows must not shrink while
        // it is up (pins / reflow would see a smaller grid).
        let home_avail = {
            let [_, b, _, _, _] = self.insets.map(|v| v / scale);
            vh - top - b - SEARCH_MB - SEARCH_H - SEARCH_MT
        };
        // The card stays put inside [top inset, search box); only its rows
        // scroll (touch drags arrive as scroll-wheel events with momentum).
        // justify_end hugs a short list to the pill; a long one shrinks the
        // card to the space available (min_h_0) and the inner list scrolls.
        // Contacts sit nearest the pill when the best one beats every app /
        // settings hit; otherwise above the hits with the recordings rows.
        let (contact_rows, contact_best) = self.contact_result_rows(cx);
        let contacts_first = !contact_rows.is_empty() && hits.first().is_some_and(|h| contact_best > h.score());
        let (mut rec_rows, mut near_rows) = (vec![], vec![]);
        if contacts_first { near_rows = contact_rows } else { rec_rows = contact_rows }
        rec_rows.extend(self.rec_result_rows(cx));
        rec_rows.splice(0..0, self.web_result_rows(cx));
        let palette = self.palette_rows();
        let in_palette = self.palette_text().is_some();
        let hits = if in_palette { vec![] } else { hits };
        let rec_rows = if in_palette { self.palette_view(&palette, cx) } else { rec_rows };
        let near_rows = if in_palette { vec![] } else { near_rows };
        // Re-anchor on the best hit (drawn last) when the query, the space, or the
        // row count changes: settings / contacts / web rows land after the first
        // layout and would otherwise push the best hit below the fold.
        let anchor = (self.search.text().to_string(), avail.round() as i32, hits.len() + rec_rows.len() + near_rows.len());
        if self.scrolled_for.as_ref() != Some(&anchor) {
            self.scrolled_for = Some(anchor);
            self.results_pinned = true;
            // Fade and thumb read the offset after this layout: draw once more.
            window.request_animation_frame();
        }
        // Rows animate in and late rows land after a query changes, so one
        // scroll_to_bottom goes stale: hold the best hit (drawn last) in view
        // every frame until the user scrolls the list themselves.
        if self.results_pinned {
            self.scroll.scroll_to_bottom();
        }
        // C5: the frequent card rises in / sinks out on its own level; a fresh
        // showing restarts the icons' stagger.
        let freq_on = self.config.search_on_home && self.search.text().is_empty() && self.keyboard && !self.drawer_open();
        let freq_lv = self.tog(130, 0, freq_on);
        if freq_on && self.frequent_lv.get() <= 0.0 {
            self.frequent_epoch.set(self.frequent_epoch.get().wrapping_add(1));
            self.frequent_at.set(Instant::now());
        }
        self.frequent_lv.set(freq_lv);
        let frequent = (freq_lv > 0.0).then(|| self.frequent_view(cx));
        // Card inner width: viewport less safe insets, mx_3 each side, border each side.
        let vw_now: f32 = window.viewport_size().width.into();
        let row_w = vw_now - left - right - 24.0 - 2.0 * tang_ui::tokens::BORDER;
        // Results motion (N): keys as drawn (best hit last); while the card
        // sinks after the list empties, the last rows stay drawn.
        let rm_now = Instant::now();
        let rm_scale = self.motion_k(cx);
        let rm_keys: Vec<String> = hits.iter().rev().map(|h| self.hit_key(h)).collect();
        self.results_motion.update(&rm_keys, row_h(), rm_now, rm_scale);
        if !hits.is_empty() {
            self.results_kept = hits.clone();
        }
        let shown: Vec<AnyHit> = if hits.is_empty() && !self.results_motion.drawn_keys(rm_now).is_empty() {
            let cat = settings_catalog();
            self.results_kept
                .iter()
                .filter(|h| match h {
                    AnyHit::App(h) => h.index < self.apps.len(),
                    AnyHit::Setting(h) => h.index < cat.entries.len(),
                    AnyHit::Action(_) => true,
                })
                .cloned()
                .collect()
        } else {
            hits.clone()
        };
        if self.results_motion.moving(rm_now) {
            window.request_animation_frame();
        }
        let (card_dy, card_op) = self.results_motion.card(rm_now);
        if self.fx.rec_card.sync_flag(&mut self.fx.a, !rec_rows.is_empty(), self.fx.env.reduced()) {
            window.request_animation_frame();
        }
        let rec_card = self.fx.rec_card.look(&self.fx.a, self.fx.ds());
        // Row icon stickers flag their own moments while the rows build.
        let (n_shown, rec_above) = (shown.len(), !rec_rows.is_empty());
        let hit_rows: Vec<AnyElement> = shown
            .iter()
            .rev()
            .enumerate()
            .map(|(vi, h)| {
                // vi 0 is the top row; only the list's ends extend past the pitch.
                let ends = ends_slop(vi == 0 && !rec_above, vi + 1 == n_shown, row_slop());
                let m = self.results_motion.row(&self.hit_key(h), rm_now);
                // motion: static (invisible a11y nodes)
                let a11y = self.a11y.on().then(|| match h {
                    AnyHit::App(h) => {
                        let a = &self.apps[h.index];
                        let base = tang_core::a11y::app(&a.label, a.work, a.private, a.paused);
                        // Speak the reason the row shows (keyword or "in <folder>"): spoken
                        // labels match the visible text (2026-12-04 regression batch B).
                        let why = h.reason.as_ref()
                            .filter(|k| self.config.search.shows_reason(k) && k.source != tang_core::Source::Profile)
                            .map(|k| k.text.to_string())
                            // motion: static (a string value, not a mount)
                            .or_else(|| h.reason.is_none().then(|| self.layout.folder_of(&a.id)).flatten().map(|f| format!("in {}", f.name)));
                        match why { Some(w) => format!("{base}, {w}"), None => base }
                    }
                    AnyHit::Setting(h) => settings_catalog().entries[h.index].title.clone(),
                    AnyHit::Action(h) => h.action.title().to_string(),
                }).and_then(|text| self.a11y.mark_box(format!("row/{}", self.hit_key(h)), tang_core::a11y::Role::Button, text, tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::LONG_CLICKABLE, 0.0, ends));
                let el = match h {
                    AnyHit::App(h) => self.row(h, row_w, ends, window, cx).into_any_element(),
                    AnyHit::Setting(h) => self.setting_row(h, row_w, ends, window, cx).into_any_element(),
                    AnyHit::Action(h) => self.action_row(h, row_w, ends, window, cx).into_any_element(),
                };
                // Pop-in rise + re-rank slide; rows clip to the card.
                // Its height is known, so the list measures one box per row.
                div().flex_none().w_full().h(px(row_h())).relative().top(px(m.rise + m.dy)).opacity(m.opacity).child(boxed(el).size_full()).children(a11y).into_any_element()
            })
            .collect();
        if self.icons_moving.get() {
            window.request_animation_frame();
        }
        // Scroll state from the last layout: top fade when rows sit above,
        // and a thumb inset from the right edge, clear of the corner curves.
        let (off, max, view_h) = (-f32::from(self.scroll.offset().y), f32::from(self.scroll.max_offset().y), f32::from(self.scroll.bounds().size.height));
        // C13 (P8): the thumb and the top fade come and go with α, not at once.
        let thumb_now = tang_ui::results::thumb(view_h, max, off);
        if let Some(th) = thumb_now {
            self.last_thumb.set(th);
        }
        let thumb_a = self.tog(93, 0, thumb_now.is_some()).clamp(0.0, 1.0);
        let thumb = (thumb_a > 0.0).then(|| {
            let (y, h) = thumb_now.unwrap_or(self.last_thumb.get());
            use tang_ui::results::metrics::*;
            div().absolute().top(px(y)).right(px(THUMB_RIGHT)).w(px(THUMB_W)).h(px(h)).rounded_full().opacity(thumb_a).bg(ca(t.text_dim(), THUMB_ALPHA))
        });
        // Top fade: six 6 dp surface bands, faded in / out at offset 0.
        let fade_a = self.tog(94, 0, tang_ui::results::fade_visible(max, off)).clamp(0.0, 1.0);
        let fade = (fade_a > 0.0 && !tang_ui::skin::on()).then(|| {
            use tang_ui::results::metrics::*;
            let s = t.surface();
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .rounded_t(px(INNER_RADIUS))
                .overflow_hidden()
                .flex()
                .flex_col()
                .opacity(fade_a)
                .children(FADE_ALPHAS.iter().map(move |&a| div().h(px(FADE_BAND)).bg(ca(s, a))))
        });
        // No hits for a typed query: the same "nothang matches" card as the
        // drawer filter, with the web fallback (Pixel always offers one), so
        // the pill never sits over an empty screen. Fades with tog 249 (P9).
        let no_hits = !self.search.text().trim().is_empty() && shown.is_empty() && rec_rows.is_empty() && self.drawer.target < 1.0;
        let empty_a = self.tog(249, 0, no_hits).clamp(0.0, 1.0);
        let empty_card = (empty_a > 0.0).then(|| {
            let q = self.search.text().to_string();
            tang_ui::card(&t)
                .when(!tang_ui::skin::on(), |d| d.bg(c(t.surface())))
                .mx_4()
                .mb_2()
                .p_4()
                .opacity(empty_a)
                .relative()
                .top(px(8.0 * (1.0 - empty_a)))
                .flex()
                .flex_col()
                .gap_2()
                .text_color(c(t.text()))
                .child({
                    let msg = format!("Nothang matches “{}”", self.search.text().trim());
                    div().relative().children(self.a11y.mark("results-nomatch", tang_core::a11y::Role::View, format!("{msg}. Check T9 mode, or ask the web."), 0)).child(msg)
                })
                .child(div().ty(Type::P).text_color(c(t.text_dim())).child("Check T9 mode, or ask the web."))
                .child(
                    div()
                        .id("results-web")
                        .relative()
                        .children(self.a11y.mark_slop("results-web", tang_core::a11y::Role::Button, "Search the web", tang_core::a11y::flag::CLICKABLE, 6.0))
                        .self_start()
                        .px_4()
                        .py_2()
                        .rounded(px(18.0))
                        .map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(18.0, tang_ui::skin::Kind::Raised)).text_color(c(t.accent())) } else { d.bg(c(t.accent())).text_color(c(t.bg())) })
                        .child("Search the web ↗")
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            actions::web_search(&q);
                            v.blur_field();
                            cx.notify();
                        })),
                )
        });
        let results = div()
            .id("results")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_end()
            // Empty space above the results: a tap clears the pill and goes home.
            .child(
                div()
                    .id("results-gap")
                    .flex_1()
                    .min_h(px(24.0))
                    .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                        v.dismiss_search();
                        cx.notify();
                    }))
                    // gpui turns a touch that drifts past the 8 px slop (or
                    // lands on a coasting fling) into a pan and sends no mouse
                    // down: a sloppy tap or a short drag here dismisses too.
                    .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, _w, cx| {
                        if e.touch_phase == TouchPhase::Started {
                            v.dismiss_search();
                            cx.notify();
                        }
                    })),
            )
            .children(frequent)
            .children(empty_card)
            // motion: static (results_motion keeps the rows drawn while the card sinks: card_dy / card_op)
            .when(!shown.is_empty() || !rec_rows.is_empty(), |d| {
                d.child(
                    tang_ui::card(&t)
                        // Opaque: the match highlight's AA check is against solid surface (F).
                        .when(!tang_ui::skin::on(), |d| d.bg(c(t.surface())))
                        .relative()
                        // Rise / sink from behind the pill (it is drawn above the card).
                        // C12: with recording rows the card rises on its own presence (no forced 0/1).
                        .top(px(if rec_rows.is_empty() { card_dy } else { rec_card.dy }))
                        .opacity(if rec_rows.is_empty() { card_op } else { rec_card.alpha })
                        .min_h_0()
                        .mx(px(12.0))
                        .mb_1()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(
                            div()
                                .id("result-rows")
                                .flex_1()
                                .min_h_0()
                                .py_1()
                                .flex()
                                .flex_col()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                // A drag is a scroll, not a long press; redraw the fade and thumb.
                                .on_scroll_wheel(cx.listener(|v, _: &ScrollWheelEvent, _w, cx| {
                                    v.press = None;
                                    // The user scrolled: stop holding the best hit in view.
                                    v.results_pinned = false;
                                    cx.notify();
                                }))
                                .children(rec_rows)
                                .children(hit_rows)
                                .children(near_rows),
                        )
                        .children(fade)
                        .children(thumb),
                )
            });

        // The key names the mode a tap switches to: in T9 it offers letters
        // (keyboard glyph only), in letters it offers T9 (the word only).
        let mode_key: AnyElement = match self.kb_mode {
            KeyboardMode::T9 => popup::glyph(popup::Glyph::Keyboard, c(t.bg())).into_any_element(),
            KeyboardMode::Text => div().font_weight(gpui::FontWeight::BOLD).child("T9").into_any_element(),
        };
        // Pill body y (window): its slot at the bottom, or the drawer's pill slot
        // once the rising sheet reaches it (same top inset + SEARCH_MT).
        let rest_y = vh - bottom - SEARCH_MB - SEARCH_H;
        let slot_y = vh * (1.0 - self.drawer.pos) + top + SEARCH_MT;
        let pill_body_y = if self.drawer_open() { rest_y.min(slot_y) } else { rest_y };
        self.cmd_rect.set(Some([left + 16.0, pill_body_y, vw_now - left - right - 32.0, SEARCH_H]));
        // One pill: it filters the drawer while the drawer is open.
        let filtering = self.drawer_open();
        let pill_state = self.pill_state();
        // The pill's text is the shared field with the noodle caret (§6.1).
        let search_on = self.focused == Some(FocusedField::Search) && self.pill.focused && pill_state.accepts_input();
        self.search.set_focused(search_on);
        let label = {
            // v2 paper look: the bar is pressed into the paper, so its text is ink.
            let ink = if tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) { tang_ui::wall_text_pair(t.text(), t.bg()).0 } else { t.bg() };
            let style = tang_ui::text_field::TextFieldStyle::on(&t, ink, ink).noodle(ink);
            div().w_full().child(self.text_field_el("pill-field", FocusedField::Search, &style, if self.kb_mode == KeyboardMode::T9 { tang_core::a11y::pill_hint_t9(filtering) } else { tang_core::a11y::pill_hint(filtering) }, cx)).into_any_element()
        };
        // Long-press popup: animate, and drop it once the close finishes.
        let vw: f32 = window.viewport_size().width.into();
        let area = avail.round() as i32;
        if let Some(m) = &mut self.menu {
            match m.layout {
                None => m.layout = Some(area),
                Some(a) if a != area => {
                    log::info!("menu dropped: layout moved");
                    self.menu = None;
                    // Rows were already built with the pressed highlight: redraw.
                    window.request_animation_frame();
                }
                _ => {}
            }
        }
        if self.settings_open {
            self.recordings_prepare(cx);
        }
        // A13: drawn while its presence is mounted (open flag restored for the exit's view call).
        let rec_restore = !self.rec.open && self.fx.rec.mounted();
        if rec_restore {
            self.rec.open = true;
        }
        let rec_overlay = self.fx.rec.mounted().then(|| self.rec_view(top, bottom, cx));
        if rec_restore {
            self.rec.open = false;
        }
        // On paper that screen has no backdrop of its own, so home fades out under it.
        let under_rec = if self.glass_menus() { 1.0 - self.tog(271, 0, self.page_over()).clamp(0.0, 1.0) } else { 1.0 };
        // No backdrop of our own: the window is transparent over the system
        // wallpaper, which follows the bundle in effect once things settle.
        self.sync_system_wallpaper((vw * scale).round() as u32, (vh * scale).round() as u32, cx);
        // Special pages (Recordings; Feed in Phase 7): full height down to the
        // floating page dots, no dock or pill.
        let on_home = self.search.text().is_empty() && (!self.keyboard || self.editing_wordmark || self.feed_has_focus() || self.radar_has_focus() || self.rec_has_focus()) && !self.drawer_open();
        let kind = self.page_kind();
        // motion: static (special pages ride page_x and the far jump (jump_look))
        let mut special_dots_a = 1.0;
        let special = (on_home && matches!(kind, tang_core::pager::PageKind::Recordings | tang_core::pager::PageKind::Feed | tang_core::pager::PageKind::Radar | tang_core::pager::PageKind::Models)).then(|| {
            let dots_h = 40.0;
            let page = if kind == tang_core::pager::PageKind::Feed {
                self.feed_page(top, bottom + dots_h, window, cx)
            } else if kind == tang_core::pager::PageKind::Radar {
                self.radar_page(top, bottom + dots_h, window, cx)
            } else if kind == tang_core::pager::PageKind::Models {
                self.models_page(top, bottom + dots_h, window, cx)
            } else {
                self.recordings_page(top, bottom + dots_h, window, cx)
            };
            // Feed bottom sheets draw inside `page`; the dots pill sits above it in
            // z, so fade it out with the sheet (and back in as it leaves) instead of
            // floating over sheet and scrim.
            let dots_a = tang_core::motion::under_sheet_alpha(
                (kind == tang_core::pager::PageKind::Feed && self.fx.feed_sheet.mounted()).then(|| self.fx.feed_sheet.progress(&self.fx.a)));
            // The article reader is a full sub-screen: the dots would sit on
            // its last lines, so they fade out while it's open (and back).
            let reading = kind == tang_core::pager::PageKind::Feed && self.feed_reading();
            let dots_a = dots_a * (1.0 - self.tog(248, 0, reading).clamp(0.0, 1.0));
            // The radar's sources sheet takes the bottom of the page too.
            let dots_a = if kind == tang_core::pager::PageKind::Radar && self.glass_menus() { dots_a * (1.0 - self.radar_out()) } else { dots_a };
            // The feed page's reader push (fx.feed_screen) and this fade are
            // set after the clock's frame request; without this, Back from
            // the reader froze on the list's first (transparent) frame.
            if self.fx.needs_frame() || self.icons_moving.get() {
                window.request_animation_frame();
            }
            special_dots_a = dots_a;
            let off = self.page_offset_px(vw);
            // C3: a far jump onto a special page slides it in from ±96 dp with α too.
            let (ja, jdx) = self.fx.jump_look();
            div()
                .id("special-page")
                .absolute()
                .inset_0()
                .opacity(ja * under_rec)
                .when(under_rec <= 0.0, |d| d.invisible())
                .child(div().absolute().inset_0().left(px(off + jdx)).right(px(-off - jdx)).child(page))
                .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, w, cx| {
                    let vw: f32 = w.viewport_size().width.into();
                    // Widget edit owns every drag: no page swipes under it.
                    if v.widget_edit.is_some() {
                        return;
                    }
                    if v.page_pan(e, vw) {
                        cx.notify();
                    }
                }))
                .into_any_element()
        });
        let mut menu_els: Vec<AnyElement> = Vec::new();
        self.menu_overscroll_tick();
        if let Some(m) = &self.menu {
            let k = self.menu_k(cx);
            let (p, moving) = popup::open_progress_dur(m.opened, m.closing, k, if m.close_tap { popup::CLOSE_TAP } else { popup::CLOSE });
            if moving {
                window.request_animation_frame();
            }
            if m.closing.is_some() && !moving {
                self.menu = None;
                window.request_animation_frame();
            } else {
                // Scrim: the theme `bg` at 55 % × p over the whole screen
                // except the anchor; any tap or drag on it closes the menu.
                let t = self.themes.active();
                let alpha = popup::open_style(p).scrim;
                let dismiss = |d: gpui::Stateful<gpui::Div>| {
                    d.occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                            v.close_menu();
                            cx.notify();
                        }))
                        .on_scroll_wheel(cx.listener(|v, _: &ScrollWheelEvent, _w, cx| {
                            v.close_menu();
                            cx.notify();
                        }))
                };
                let m = self.menu.as_ref().unwrap();
                if let Some(icon) = self.menu_icon(m) {
                    // Tiles: scrim everything, then redraw the lifted icon above it.
                    menu_els.push(dismiss(popup::scrim(t, alpha).id("scrim-all").top_0().bottom_0()).children(self.a11y.mark(crate::a11y::SCRIM, tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_MENU, tang_core::a11y::flag::DISMISSABLE)).into_any_element());
                    menu_els.extend(self.menu_anchor_icon(m, icon, cx));
                } else {
                    // Result rows: the pressed row's 40 dp band stays clear
                    // (full width), keeping its pressed highlight.
                    let (band_top, band_bottom) = popup::clear_band(m.y, vh);
                    menu_els.push(dismiss(popup::scrim(t, alpha).id("scrim-top")).top_0().h(px(band_top)).children(self.a11y.mark(crate::a11y::SCRIM, tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_MENU, tang_core::a11y::flag::DISMISSABLE)).into_any_element());
                    menu_els.push(dismiss(div().id("scrim-row").absolute().left_0().right_0()).top(px(band_top)).h(px(band_bottom - band_top)).children(self.a11y.mark("menu-scrim/row", tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_MENU, tang_core::a11y::flag::DISMISSABLE)).into_any_element());
                    menu_els.push(dismiss(popup::scrim(t, alpha).id("scrim-bottom")).top(px(band_bottom)).bottom_0().children(self.a11y.mark("menu-scrim/bottom", tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_MENU, tang_core::a11y::flag::DISMISSABLE)).into_any_element());
                }
                let m = self.menu.as_ref().unwrap();
                menu_els.extend(self.menu_view(m, p, vw, vh, top, bottom, left, cx));
                // menu_view flags motion (tab pill/list slide, shake, overscroll
                // return) after the top-of-render check, so request the next
                // frame here or the motion only advances on unrelated events.
                if self.icons_moving.get() {
                    window.request_animation_frame();
                }
            }
        }
        let home_look = self.fx.home.look(&self.fx.a, self.fx.ds());
        // C3: during a far jump the pill blends from the source page's chrome to the target's.
        // While a folder or the wordmark owns the keyboard, the search pill
        // fades out instead of riding up on the IME with a second caret.
        let other_field = self.tog(247, 0, self.folder_rename.is_some() || self.editing_wordmark).clamp(0.0, 1.0);
        let chrome_a = self.fx.jump_chrome(self.chrome_alpha(vw));
        // The drop targets take the command bar's place during a drag.
        let bar_a = if self.fx.drop_bar.mounted() { self.fx.drop_bar.look(&self.fx.a, self.fx.ds()).alpha } else { 0.0 };
        let pill_a = chrome_a * (1.0 - other_field) * (1.0 - bar_a) * under_rec;
        let dots_el = {
            let under = if special.is_some() { special_dots_a } else if self.fx.home.mounted() { home_look.alpha * (1.0 - self.drawer.pos.clamp(0.0, 1.0)) } else { 0.0 };
            let moving = self.page_offset_px(vw) != 0.0 || self.fx.jump_look() != (1.0, 0.0);
            let dy = if special.is_some() { 0.0 } else { home_look.dy };
            self.dots_pill(&t, chrome_a, under * under_rec, dy, top + home_avail, vh - bottom - 8.0 - DOTS_H, moving, cx)
        };
        let err_lv = self.tog(95, 0, self.pill_state() == tang_ui::PillState::Error);
        let (jump_a, jump_dx) = self.fx.jump_look();
        // C23: native widgets follow the grid page (offset, far jump) and home's α.
        if !self.special_page_shown() {
            let off = self.page_offset_px(vw);
            self.widgets_motion(scale, off + jump_dx, chrome_a * home_look.alpha * jump_a * under_rec);
        }
        // Overlays (motion-entrances step 3): each drawn through its presence,
        // so it enters and exits (HOME / Back clear state; the Fx plays the exit).
        use fx_view::{drawn, drawn_flag, Layers};
        let ov_home_menu = { let e = drawn!(self, home_menu, home_menu, self.home_menu_view(vw, vh, bottom, cx)); self.fx.layer(&self.fx.home_menu, e, Layers::ScrimFirst) };
        let ov_widget_menu = { let e = drawn!(self, widget_menu, widget_menu, self.widget_menu_view(vw, cx)); self.fx.layer(&self.fx.widget_menu, e, Layers::ScrimFirst) };
        let ov_lowdown_menu = { let e = drawn!(self, lowdown_menu, lowdown_menu, self.lowdown_menu_view(vw, f32::from(window.viewport_size().height), cx)); self.fx.layer(&self.fx.lowdown_menu, e, Layers::ScrimFirst) };
        let ov_day_sheet = { let e = drawn_flag!(self, day_sheet, day_sheet, self.day_sheet_view(vw, cx)); self.fx.layer(&self.fx.day_sheet, e, Layers::ScrimFirst) };
        let ov_weather_details = { let e = drawn_flag!(self, weather_details, weather_details, self.weather_details_view(vw, cx)); self.fx.layer(&self.fx.weather_details, e, Layers::ScrimFirst) };
        let ov_weather_sheet = { let e = drawn!(self, weather_sheet, weather_sheet, self.weather_sheet_view(vw, cx)); self.fx.layer(&self.fx.weather_sheet, e, Layers::ScrimFirst) };
        let ov_calendars = { let e = drawn!(self, calendars, calendars, self.calendars_view(vw, vh, cx)); self.fx.layer(&self.fx.calendars, e, Layers::ScrimFirst) };
        self.config_poll_pick();
        self.wall_sample_refresh(cx);
        let ov_import = { let e = drawn!(self, config_import, config_import, self.config_import_view(vw, cx)); self.fx.layer(&self.fx.config_import, e, Layers::ScrimFirst) };
        let ov_icon_picker = { let e = drawn!(self, icon_picker, icon_picker, self.icon_picker_view(vw, cx)); self.fx.layer(&self.fx.icon_picker, e, Layers::ScrimFirst) };
        let ov_widget_picker = { let e = drawn!(self, widget_picker, widget_picker, self.widget_picker_view(top, bottom, cx)); self.fx.layer_one(&self.fx.widget_picker, e) };
        let ov_pin = { let e = drawn!(self, pin_request, pin, self.pin_sheet_view(cx)); self.fx.layer_one(&self.fx.pin, e) };
        let ov_folder_menu = { let e = drawn!(self, folder_menu, folder_menu, self.folder_menu_view(vw, cx)); self.fx.layer(&self.fx.folder_menu, e, Layers::ScrimFirst) };
        let ov_folder_remove = { let e = drawn!(self, folder_confirm_remove, folder_remove, self.folder_remove_view(cx)); self.fx.layer_one(&self.fx.folder_remove, e) };
        let ov_shape = { let e = drawn_flag!(self, shape_picker, shape_picker, self.shape_picker_view(cx)); self.fx.layer_one(&self.fx.shape_picker, e) };
        let ov_drop_bar = self.fx.layer(&self.fx.drop_bar, self.drop_bar_view(vw).into_iter().collect(), Layers::All);
        let ov_snack = self.snackbar_view(cx);
        // snackbar_view flags its rise / fade after the top-of-render check.
        if ov_snack.is_some() && self.icons_moving.get() {
            window.request_animation_frame();
        }
        // A1 settings push from the right (§5.4); A13 recordings over it.
        let ov_settings = { let e = drawn_flag!(self, settings_open, settings, self.fx.settings.mounted().then(|| self.settings_view(vw, top, bottom, cx))); self.fx.layer(&self.fx.settings, e.into_iter().collect(), Layers::Push) };
        let ov_rec = self.fx.layer(&self.fx.rec, rec_overlay.into_iter().collect(), Layers::Push);
        // B10 (P3): the resize overlay enters / exits; on exit its ring fades where it was.
        let ov_widget_edit = if self.widget_edit.is_some() {
            let e = self.widget_edit_view(cx);
            self.fx.layer(&self.fx.widget_edit, e, Layers::All)
        } else if let Some(&(_, r)) = self.fx.widget_edit.drawn() {
            let a = self.fx.widget_edit.look(&self.fx.a, self.fx.ds()).alpha;
            vec![div().absolute().left(px(r[0] + 2.0)).top(px(r[1] + 2.0)).w(px(r[2] - 4.0)).h(px(r[3] - 4.0)).rounded(px(20.0)).border_2()
                .border_color(tang_ui::enter::fade(c(t.accent()), a)).into_any_element()]
        } else {
            vec![]
        };
        let ov_preview = { let e = drawn!(self, preview, preview, self.preview_view(vw)); self.fx.layer(&self.fx.preview, e, Layers::All) };
        // Lifted widget: ghost 1:1 under the finger + footprint; enters / fades via fx.wdrag.
        let ov_wdrag = { let e = self.wdrag_view(cx); if self.wdrag.is_some() { self.fx.layer(&self.fx.wdrag, e, Layers::All) } else { e } };
        // Edit screens run their own FLIPs and toggle fades while building, so
        // ask for the next frame here: a removed page card otherwise freezes
        // half-closed until the next touch.
        let ov_edit = self.edit_view(vw, vh, top, bottom, cx);
        if self.fx.needs_frame() || self.icons_moving.get() {
            window.request_animation_frame();
        }
        div()
            .id("root")
            .relative()
            .size_full()
            // Window default face: unstyled text is DM Mono (P family), not Roboto.
            .font_family(Type::P.family())
            .font_weight(Type::P.weight())
            // Any touch on home stops a settling page dead under the finger.
            .capture_any_mouse_down(cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                if v.editing_wordmark {
                    v.finish_wordmark_edit();
                    cx.notify();
                }
                v.page_grab();
                v.touch_down = true;
                if let Some(p) = v.pending_removal.as_mut() {
                    p.touched = Some(Instant::now());
                }
                // Input wins: a running welcome jumps to its end this frame.
                if v.welcome.at.take().is_some() || v.welcome.posed && v.welcome.launched.is_none() {
                    v.welcome.posed = false;
                    cx.notify();
                }
            }))
            .child(tang_ui::skin::begin(tang_ui::skin::Surface::Paper, 1.0))
            .capture_any_mouse_up(cx.listener(|v, _: &MouseUpEvent, _w, _cx| {
                v.touch_down = false;
                if let Some(p) = v.pending_removal.as_mut() {
                    p.touched = Some(Instant::now());
                }
            }))
            .flex()
            .flex_col()
            .pt(px(top))
            .pb(px(bottom))
            .pl(px(left))
            .pr(px(right))
            .child(if special.is_some() {
                div().flex_1().into_any_element()
            } else if self.search.text().is_empty() && (!self.keyboard || self.editing_wordmark || self.folder_rename.is_some()) {
                // Typing (or the keyboard up) hides home + dock so results
                // grow straight up from the pill.
                // Home under the drawer fades out as the sheet rises. Fully open it is
                // not built at all; while the sheet slides its last drawing is kept
                // and the renderer fades it, unless something on it changed.
                let under = 1.0 - self.drawer.pos.clamp(0.0, 1.0);
                let still = home_look.alpha * jump_a * under_rec;
                let hidden = under < 0.005 && !self.places_read();
                let keep = !hidden && self.drawer_open() && still >= 1.0 && home_look.dy == 0.0 && jump_dx == 0.0 && self.home_keepable(vw);
                let fade = if keep { gpui_wgpu::emboss::set_fade(under); 1.0 } else { under };
                let el = (!hidden).then(|| self.home_layer((vw - left - right, home_avail, (left, top)), keep, cx));
                // Place app widget Views for this frame's layout right away.
                self.sync_widgets(scale, true, vw);
                // Workspace switch: the incoming page slides in from the chip's
                // side (~250 ms, ease-out; none with reduce motion).
                let slide = match self.slide_progress() {
                    Some((dir, e)) => {
                        window.request_animation_frame();
                        dir as f32 * vw * (1.0 - e)
                    }
                    None => {
                        self.ws_slide = None;
                        0.0
                    }
                };
                // Swipe up on home opens the drawer (1:1, then a spring).
                div()
                    .id("home")
                    .relative()
                    // C4 (§5.2): home returns from the search swap (α, ty +8 → 0);
                    // C3: a far page jump slides the page in from ±96 dp with α.
                    .left(px(slide + jump_dx))
                    // Under the drawer only the wallpaper shows: home fades as the sheet rises.
                    .opacity(still * fade)
                    // Glyphs don't take opacity: not drawn at all once it has faded.
                    .when(under_rec <= 0.0, |d| d.invisible())
                    .top(px(home_look.dy))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    // motion: static (markers, never drawn)
                    .when(keep, |d| d.child(fade_mark(gpui_wgpu::emboss::FADE_FROM)))
                    .children(el.map(|el| boxed(el).flex_1().min_h_0()))
                    .when(keep, |d| d.child(fade_mark(gpui_wgpu::emboss::FADE_TO)))
                    .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, w, cx| {
                        let overlay = v.drag.is_some() || v.widget_edit.is_some() || v.menu_open() || v.home_menu.is_some() || v.edit_open()
                            || v.weather_details || v.day_sheet || v.weather_sheet.is_some() || v.calendars.is_some() || v.icon_picker.is_some() || v.lowdown_menu.is_some();
                        match e.touch_phase {
                            TouchPhase::Started => v.home_pan_live = !overlay,
                            TouchPhase::Ended | TouchPhase::Cancelled => {
                                let live = std::mem::replace(&mut v.home_pan_live, false);
                                if !live {
                                    return;
                                }
                            }
                            _ => {}
                        }
                        // Momentum (no finger) after a live pan still counts;
                        // a pan that began on a sheet / menu never does.
                        if !v.home_pan_live && !matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) && v.hpan_idle() && v.sheet_ignore.is_none() && v.sheet.is_none() {
                            return;
                        }
                        if overlay {
                            return;
                        }
                        // At most 800 ms, in case the pan's end lands elsewhere.
                        if let Some(at) = v.swallow_pan {
                            if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) || at.elapsed() > Duration::from_millis(800) {
                                v.swallow_pan = None;
                            }
                            if v.swallow_pan.is_some() || matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                                return;
                            }
                        }
                        if v.weather_details || v.day_sheet || v.weather_sheet.is_some() || v.calendars.is_some() || v.icon_picker.is_some() || v.lowdown_menu.is_some() {
                            return;
                        }
                        // Page swipes come after the swallow / open-sheet checks (Phase 6).
                        let vw: f32 = w.viewport_size().width.into();
                        if v.page_pan(e, vw) {
                            cx.notify();
                            return;
                        }
                        if !v.layout.home.swipe_drawer {
                            return;
                        }
                        // Momentum (no finger) may carry a drawer pull on, never
                        // start one: a feed fling's tail lands here once HOME has
                        // brought the grid back, and would open the drawer.
                        if v.sheet.is_none() && !v.home_pan_live {
                            return;
                        }
                        let vh: f32 = w.viewport_size().height.into();
                        let dy: f32 = e.delta.pixel_delta(px(16.0)).y.into();
                        if v.sheet.is_none() && v.sheet_ignore != Some(e.position) && dy > 0.0 && v.layout.home.swipe_down_notifications {
                            // Pixel: swipe down anywhere on home pulls the shade.
                            log::info!(
                                "home pan → shade: dy={dy:.1} phase={:?} pos={:?} swallow={:?} details={} picker={}",
                                e.touch_phase, e.position, v.swallow_pan.map(|t| t.elapsed()), v.weather_details, v.icon_picker.is_some()
                            );
                            v.sheet_ignore = Some(e.position);
                            actions::expand_notifications();
                            return;
                        }
                        if v.sheet_pan(e, vh, true) {
                            cx.notify();
                        }
                    }))
                    .into_any_element()
            } else if self.fx.home.mounted() {
                // C4 (§5.2): home exits (α → 0, ty −8) behind the rising results;
                // drawn as a layer so typing never waits on it.
                let el = self.home_view(vw - left - right, home_avail, (left, top), cx);
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div().absolute().left_0().right_0().top(px(home_look.dy)).h(px(home_avail)).opacity(home_look.alpha)
                            .child(div().size_full().flex().flex_col().child(el))
                            .child(div().id("fx-exit-cover").absolute().inset_0().occlude()),
                    )
                    .child(results)
                    .into_any_element()
            } else {
                results.into_any_element()
            })
            // Layout slot for the search pill (results and first_row_y measure
            // from it); the pill itself is drawn above the drawer, below.
            .child(div().flex_none().mx_4().mt(px(SEARCH_MT)).mb(px(SEARCH_MB + tang_ui::pill::ERROR_LINE * err_lv.max(0.0))).h(px(SEARCH_H)))
            // motion: static (the drawer is its own spring, §5.1)
            .when(self.drawer_open(), |d| d.child(self.drawer_view(vw, vh, top, bottom, left, right, cx)))
            // The one search pill. At rest it sits in its slot above the bottom
            // inset; as the drawer rises, the sheet's pill slot catches it and
            // carries it up (its body follows min(rest, slot)).
            .children(special)
            // motion: static (the pill rides page_x with α = chrome_a: C1)
            .when(pill_a > 0.0, |d| d.child(
                div()
                    .id("search")
                    .absolute()
                    .opacity(pill_a)
                    .children(self.a11y.mark(
                        "search",
                        tang_core::a11y::Role::EditText,
                        tang_core::a11y::pill(self.search.text(), filtering, pill_state == tang_ui::PillState::Loading, pill_state == tang_ui::PillState::Error),
                        {
                            use tang_core::a11y::flag::*;
                            let st = pill_state;
                            CLICKABLE
                                | if self.keyboard { FOCUSED } else { 0 }
                                | if st == tang_ui::PillState::Disabled { DISABLED } else { 0 }
                                | if st.accepts_input() { EDITABLE } else { 0 }
                        },
                    ))
                    .left(px(left + 16.0 - tang_ui::pill::RESERVED_LEFT))
                    .right(px(right + 16.0 - tang_ui::pill::RESERVED_RIGHT))
                    .top(px(pill_body_y - tang_ui::pill::RESERVED_ABOVE))
                    .child(tang_ui::animated_search_pill(
                        &t,
                        tang_ui::PillMotion { state: pill_state, reduce_motion: tang_ui::pill::reduce_motion(), key_wave_ms: self.key_wave(FocusedField::Search).map(|t| (t * 1000.0) as u32), ..self.pill },
                        self.search.text().is_empty(),
                        SEARCH_H,
                        label,
                        // Keyboard toggle: text <-> phone keypad (T9). Hit box at
                        // least 48 × 48 dp; its right edge 5 dp inside the body
                        // (the body's 8 dp padding less 3), so the 18 dp glyph's
                        // (or "T9"'s) right edge lands 20 dp in (J).
                        div()
                            .id("kb-toggle")
                            .flex_none()
                            .min_w(px(48.0))
                            .mr(px(-3.0))
                            .pl_3()
                            .pr(px(16.0))
                            .h(px(SEARCH_H))
                            .flex()
                            .items_center()
                            .justify_end()
                            .text_color(c(t.bg()))
                            // v2 paper look: the mode key is an accent disc (the design's T9 button).
                            .child(if tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) {
                                div().size(px(40.0)).mr(px(-8.0)).rounded(px(20.0)).bg(c(t.accent())).flex().items_center().justify_center().child(mode_key).into_any_element()
                            } else { div().child(mode_key).into_any_element() })
                            .relative()
                            .children(self.a11y.mark("kb-toggle", tang_core::a11y::Role::Button, tang_core::a11y::kb_toggle(matches!(self.kb_mode, KeyboardMode::T9)), tang_core::a11y::flag::CLICKABLE | if pill_state.accepts_input() { 0 } else { tang_core::a11y::flag::DISABLED }))
                            .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                if v.pill_blocked_by_widget() {
                                    cx.notify();
                                    return;
                                }
                                if !v.pill_state().accepts_input() {
                                    if v.pill_state() == tang_ui::PillState::Error {
                                        v.relist(cx);
                                    }
                                    cx.notify();
                                    return;
                                }
                                v.toggle_keyboard(cx);
                                cx.notify();
                            })),
                    ))
                    // Error: the retry line under the pill (tap it or the pill).
                    .when(err_lv > 0.0, |d| {
                        // C6 (P8 in a P4 slot): the retry line rises in as its slot opens.
                        d.child(
                            div()
                                .relative()
                                .top(px(8.0 * (1.0 - err_lv)))
                                .opacity(err_lv.clamp(0.0, 1.0))
                                .ml(px(tang_ui::pill::RESERVED_LEFT))
                                // Text top at body top + 64: 8 dp under the ring, 12 under the shadow
                                // (the pill's box already ends HALO below the shadow).
                                .mt(px(12.0 - tang_ui::text_motion::HALO))
                                .child(tang_ui::pill_error_message(&t, "Couldn't load your apps · tap to retry")),
                        )
                    })
                    .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                        if v.pill_blocked_by_widget() {
                            cx.stop_propagation();
                            cx.notify();
                            return;
                        }
                        match v.pill_state() {
                            tang_ui::PillState::Error => v.relist(cx),
                            s if s.accepts_input() => v.show_keyboard(),
                            _ => {}
                        }
                        cx.notify();
                    }))
                    // Swipe up on the pill opens the drawer, carrying the query into its filter.
                    .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, w, cx| {
                        // Widget edit owns every drag: a swipe up must not open the drawer under it.
                        // `drawer_open()` turns true on this pan's own first step: only a
                        // drawer opened some other way blocks (it used to stall the pan
                        // a hair open, 2026-12-04 regression batch A).
                        if (v.drawer_open() && v.sheet.is_none()) || v.drag.is_some() || v.widget_edit.is_some() || v.menu_open() || !v.layout.home.swipe_drawer {
                            return;
                        }
                        let vh: f32 = w.viewport_size().height.into();
                        if v.sheet_pan(e, vh, true) {
                            cx.stop_propagation();
                            cx.notify();
                        } else if e.touch_phase == TouchPhase::Started {
                            // The pan's first event can carry no movement yet:
                            // keep it from the results backdrop, whose "touch
                            // started → dismiss search" dropped focus and the
                            // swipe (2026-12-04 regression batch A).
                            cx.stop_propagation();
                        }
                    }))
            ))
            .when(self.drawer.pos <= 0.001 && self.drawer.target <= 0.0 && self.sheet.is_none() && self.fx.home.mounted() && under_rec > 0.0, |d| {
                // Tang widgets are grid content: they slide with their page like
                // its icons (no chrome fade, which flashed the wordmark over the
                // Feed page mid-swipe). C21 gate: they leave and return with home
                // in the search swap (§5.2).
                let off = self.page_offset_px(vw);
                let on_grid = matches!(self.page_kind(), tang_core::pager::PageKind::Grid);
                let mut w: Vec<AnyElement> = if on_grid {
                    self.tang_widget_views(cx).into_iter().map(|e| if off == 0.0 { e } else { div().absolute().inset_0().left(px(off)).child(e).into_any_element() }).collect()
                } else {
                    vec![]
                };
                w.extend(self.tang_widget_neighbours(vw, cx));
                let a = home_look.alpha * under_rec;
                if a >= 1.0 && home_look.dy == 0.0 { d.children(w) } else { d.children(w.into_iter().map(|e| div().absolute().top(px(home_look.dy)).left_0().size_full().opacity(a).child(e))) }
            })
            // motion: static (glides with page_x; its alpha is the page's own fades)
            .children(dots_el)
            .children(ov_home_menu)
            .children(ov_widget_menu)
            .children(ov_lowdown_menu)
            .children(ov_day_sheet)
            .children(ov_weather_details)
            .children(ov_weather_sheet)
            .children(ov_calendars)
            .children(ov_icon_picker)
            .children(ov_widget_picker)
            .children(ov_pin)
            // Paper look: the folder's glass is drawn here, over everything
            // before it (the renderer copies the frame at this marker).
            .when(self.folder_motion.is_some() && tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) && gpui_wgpu::emboss::float_ok(), |d| {
                let [h, s, l] = gpui_wgpu::emboss::FLOAT_MARK;
                // Full-screen, so it sorts after everything it covers (the renderer orders
                // by overlap); the renderer never draws it.
                d.child(div().absolute().inset_0().bg(gpui::Hsla { h: 0.0, s: 0.0, l: 0.5, a: 0.004 }).border_1().border_color(gpui::Hsla { h, s, l, a: 0.004 }))
            })
            .children(self.folder_ring_view(vw, vh, top, bottom, cx))
            .children(ov_folder_menu)
            .children(ov_folder_remove)
            .children(ov_widget_edit)
            .children(ov_settings)
            // Above settings: it is opened from there.
            .children(ov_import)
            .children(ov_rec)
            .children(ov_edit)
            .children(ov_shape)
            .children(menu_els)
            .children(ov_drop_bar)
            .children(ov_snack)
            .children(self.drop_hint(cx))
            .children(self.drag_overlay())
            .children(ov_wdrag)
.children(ov_preview)
            .children(ov_safe)
            .child(drag_tracker(cx.entity().downgrade()).absolute().inset_0())
            // Last of all to paint, popups included.
            // motion: static (nothing drawn: places the paper's shapes)
            .when(emboss_proto::on(), |d| {
                let this = cx.entity().downgrade();
                d.child(gpui::deferred(canvas(|_, _, _| {}, move |_, _, window, app| { let _ = this.update(app, |v, _| v.sync_paper(window)); }).absolute().size_0()).with_priority(1000))
            })
            // Keystroke timing (keytrace builds only): end of layout+prepaint and of paint.
            // motion: static (invisible timing probe)
            .when(kt_on, |d| d.child(canvas(|_, _, _| tang_android_bridge::keytrace::mark("prepaint", ""), |_, _, _, _| tang_android_bridge::keytrace::mark("paint", "")).absolute().size_0()))
    }
}

/// Settings gear: a ring with eight teeth, stroked like `popup::glyph`.
/// A cached CPU-rasterized sprite (no GPU path; see `tang_ui::pen`).
fn gear_glyph(color: gpui::Rgba, size: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            tang_ui::pen::paint_cached(window, b, tang_ui::pen::id("gear"), color, |w, h, _| {
                use tang_ui::pen::PathBuilder;
                let s = px(w.min(h) / 24.0);
                let o = gpui::point(px(0.0), px(0.0));
                let p = |x: f32, y: f32| gpui::point(o.x + s * x, o.y + s * y);
                let mut ring = PathBuilder::stroke(s * 2.0);
                ring.move_to(p(12., 6.5));
                ring.arc_to(p(5.5, 5.5) - o, px(0.), false, true, p(12., 17.5));
                ring.arc_to(p(5.5, 5.5) - o, px(0.), false, true, p(12., 6.5));
                let mut hub = PathBuilder::stroke(s * 2.0);
                hub.move_to(p(12., 10.));
                hub.arc_to(p(2., 2.) - o, px(0.), false, true, p(12., 14.));
                hub.arc_to(p(2., 2.) - o, px(0.), false, true, p(12., 10.));
                let mut teeth = PathBuilder::stroke(s * 2.6);
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_4;
                    let (dx, dy) = (a.cos(), a.sin());
                    teeth.move_to(p(12. + 5.5 * dx, 12. + 5.5 * dy));
                    teeth.line_to(p(12. + 8.5 * dx, 12. + 8.5 * dy));
                }
                vec![ring, hub, teeth]
            });
        },
    )
    .size(px(size))
}

/// Small stroked chevron (swipe-up hint / generic arrow): a cached sprite.
fn chevron(color: gpui::Rgba, up: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            tang_ui::pen::paint_cached(window, b, tang_ui::pen::id(if up { "chevron-up" } else { "chevron-down" }), color, |w, h, sf| {
                let (cxp, top, bot) = (w / 2.0, h * 0.3, h * 0.7);
                let pt = |x: f32, y: f32| gpui::point(px(x), px(y));
                let mut p = tang_ui::pen::PathBuilder::stroke(px(2.0 * sf));
                let (a, m) = if up { (bot, top) } else { (top, bot) };
                p.move_to(pt(cxp - 8.0 * sf, a));
                p.line_to(pt(cxp, m));
                p.line_to(pt(cxp + 8.0 * sf, a));
                vec![p]
            });
        },
    )
    .w(px(32.0))
    .h(px(12.0))
}

/// Six-dot drag handle (2 × 3 dots).
fn drag_dots(color: gpui::Rgba) -> impl IntoElement {
    div().flex().gap(px(2.0)).children((0..2).map(move |_| {
        div().flex().flex_col().gap(px(2.0)).children((0..3).map(move |_| div().size(px(2.0)).rounded(px(2.0)).bg(color)))
    }))
}


/// See `LauncherView::theme_stage`.
pub(crate) struct ThemeStage {
    /// Preset id stamped on `target` at commit.
    pub bundle: String,
    /// `state.looks` key the preset applies to.
    pub target: String,
    pub at: Instant,
    pub wait: std::collections::HashSet<AppId>,
    pub icons: HashMap<AppId, (IconStamp, Arc<RenderImage>)>,
}

#[cfg(test)]
mod motion_k_tests {
    #[test]
    fn reduce_motion_shortens_never_zero() {
        // Reduce motion shortens, never cuts.
        assert_eq!(super::motion_k(1.0, true), 0.5);
        assert_eq!(super::motion_k(0.0, false), 0.25);
        assert_eq!(super::motion_k(1.0, false), 1.0);
    }
}

#[cfg(test)]
mod notif_badge_layout_tests {
    use super::*;

    /// The badge text a tile draws for the bridge's count: nothing, the dot,
    /// or the capped number (ui.rs draws a chip for the label).
    fn drawn_label(count: u32) -> Option<&'static str> {
        NotifBadge::for_count(count.max(1)).label()
    }

    #[test]
    fn one_notification_keeps_the_dot() {
        assert_eq!(drawn_label(1), None);
    }

    #[test]
    fn several_notifications_show_a_count() {
        assert_eq!(drawn_label(3), Some("3"));
        assert_eq!(drawn_label(9), Some("9"));
        assert_eq!(drawn_label(12), Some("9+"));
    }

    #[test]
    fn count_chip_widens_one_glyph_at_a_time() {
        // A single glyph is a circle `h` wide; "9+" is two glyphs, 4 dp wider.
        assert_eq!(notif_count_w("3", 14.0), 14.0);
        assert_eq!(notif_count_w("9+", 14.0), 18.0);
    }

    #[test]
    fn dot_size_follows_the_icon_and_stays_legible() {
        assert_eq!(notif_dot_size(24.0), 8.0);
        assert_eq!(notif_dot_size(32.0), 8.0);
        assert_eq!(notif_dot_size(48.0), 12.0);
    }
}

#[cfg(test)]
mod overlay_rule_tests {
    /// Minimal flag struct mirroring the overlay flags that
    /// `overlays_cover_home` consults. Full `LauncherView` is not
    /// host-constructible (Android-only, depends on gpui-mobile and JNI), so
    /// we test the predicate logic on this standalone representation.
    struct OverlayFlags {
        drawer: bool,
        menu: bool,
        home_menu: bool,
        widget_menu: bool,
        widget_picker: bool,
        settings_open: bool,
        shape_picker: bool,
        pin_request: bool,
        widget_edit: bool,
        folder_open: bool,
        folder_menu: bool,
        folder_confirm_remove: bool,
        preview: bool,
        edit_screen: bool,
        edit_add_page: bool,
        edit_picker: bool,
        edit_confirm: bool,
        weather_sheet: bool,
        weather_details: bool,
        day_sheet: bool,
        calendars: bool,
        icon_picker: bool,
        lowdown_menu: bool,
        drag_lifted: bool,
        wdrag_lifted: bool,
    }

    /// Standalone version of `overlays_cover_home` operating on the minimal
    /// flag struct. Must stay in sync with the real method.
    fn overlays_cover_home(f: &OverlayFlags) -> bool {
        f.drawer
            || f.menu
            || f.home_menu
            || f.widget_menu
            || f.widget_picker
            || f.settings_open
            || f.shape_picker
            || f.pin_request
            || f.widget_edit
            || f.folder_open
            || f.folder_menu
            || f.folder_confirm_remove
            || f.preview
            || f.edit_screen
            || f.edit_add_page
            || f.edit_picker
            || f.edit_confirm
            || f.weather_sheet
            || f.weather_details
            || f.day_sheet
            || f.calendars
            || f.icon_picker
            || f.lowdown_menu
            || f.drag_lifted
            || f.wdrag_lifted
    }

    #[test]
    fn no_flags_shows_widgets() {
        let f = OverlayFlags { drawer: false, menu: false, home_menu: false, widget_menu: false, widget_picker: false, settings_open: false, shape_picker: false, pin_request: false, widget_edit: false, folder_open: false, folder_menu: false, folder_confirm_remove: false, preview: false, edit_screen: false, edit_add_page: false, edit_picker: false, edit_confirm: false, weather_sheet: false, weather_details: false, day_sheet: false, calendars: false, icon_picker: false, lowdown_menu: false, drag_lifted: false, wdrag_lifted: false };
        assert!(!overlays_cover_home(&f), "all flags clear → widgets shown");
    }

    /// Walk every overlay flag: with all others clear, setting ANY single one
    /// must hide widgets (overlays_cover_home returns true).
    #[test]
    fn every_flag_hides_widgets() {
        let base = OverlayFlags { drawer: false, menu: false, home_menu: false, widget_menu: false, widget_picker: false, settings_open: false, shape_picker: false, pin_request: false, widget_edit: false, folder_open: false, folder_menu: false, folder_confirm_remove: false, preview: false, edit_screen: false, edit_add_page: false, edit_picker: false, edit_confirm: false, weather_sheet: false, weather_details: false, day_sheet: false, calendars: false, icon_picker: false, lowdown_menu: false, drag_lifted: false, wdrag_lifted: false };

        let cases: Vec<(&str, fn(&mut OverlayFlags))> = vec![
            ("drawer",            |f| f.drawer = true),
            ("menu",              |f| f.menu = true),
            ("home_menu",         |f| f.home_menu = true),
            ("widget_menu",       |f| f.widget_menu = true),
            ("widget_picker",     |f| f.widget_picker = true),
            ("settings_open",     |f| f.settings_open = true),
            ("shape_picker",      |f| f.shape_picker = true),
            ("pin_request",       |f| f.pin_request = true),
            ("widget_edit",       |f| f.widget_edit = true),
            ("folder_open",       |f| f.folder_open = true),
            ("folder_menu",       |f| f.folder_menu = true),
            ("folder_confirm_remove", |f| f.folder_confirm_remove = true),
            ("preview",           |f| f.preview = true),
            ("edit_screen",       |f| f.edit_screen = true),
            ("edit_add_page",     |f| f.edit_add_page = true),
            ("edit_picker",       |f| f.edit_picker = true),
            ("edit_confirm",      |f| f.edit_confirm = true),
            ("weather_sheet",     |f| f.weather_sheet = true),
            ("weather_details",   |f| f.weather_details = true),
            ("day_sheet",         |f| f.day_sheet = true),
            ("calendars",         |f| f.calendars = true),
            ("icon_picker",       |f| f.icon_picker = true),
            ("lowdown_menu",      |f| f.lowdown_menu = true),
            ("drag_lifted",       |f| f.drag_lifted = true),
            ("wdrag_lifted",      |f| f.wdrag_lifted = true),
        ];

        for (name, setter) in cases {
            let mut f = OverlayFlags { ..base };
            setter(&mut f);
            assert!(overlays_cover_home(&f), "{name} alone should hide widgets");
        }
    }

    /// Leaked-id reconciliation regression: given a bound set and a layout
    /// missing ids (not during undo/pending/drag windows), leaked_widget_ids
    /// returns exactly the leaked ones; suppressed when pending is set.
    /// Uses tang_core::Layout which IS host-constructible.
    #[test]
    fn leaked_widget_ids_regression() {
        use tang_core::layout::{HostedWidget, Layout};
        use tang_core::Config;

        let mut l = Layout::migrate(&Config::default());
        let w = |id| HostedWidget {
            id,
            provider: "p/P".into(),
            rows: 1,
            min_rows: 1,
            at: None,
            cols: 4,
            page: "home".into(),
            ws: None,
            min_cols: 0,
            max_cols: 0,
            max_rows: 0,
        };
        l.widgets = vec![w(5), w(-1)];

        // id 7 is bound but not in layout → leaked.
        assert_eq!(l.leaked_widget_ids(&[5, 7, 9], Some(9)), vec![7], "layout id and mid-bind id stay");
        // No bound id outside layout.
        assert!(l.leaked_widget_ids(&[5], None).is_empty());
        // read_only skips everything.
        l.read_only = true;
        assert!(l.leaked_widget_ids(&[7], None).is_empty(), "never trust a newer Tang's layout");
    }
}


/// Re-arm background jobs on every start. A package update or force-stop cancels
/// all of the app's JobScheduler jobs, and the feed/smart ones were otherwise only
/// scheduled once the Feed page opened. Each Java `configure` is a no-op when the
/// job is already pending. Off the UI thread: the smart flag lives in feed.db.
fn reschedule_jobs(layout: &Layout) {
    let w = layout.weather.clone();
    let feed = layout.home.feed;
    // Benched device calendars must be out before the first lowdown query.
    let cal = tang_core::calendar::CalendarPrefs::load(&tang_android_bridge::calendar::prefs_path(&actions::files_dir()));
    tang_android_bridge::calendar::set_hidden(&tang_android_bridge::calendar::hidden_csv(&cal));
    std::thread::spawn(move || {
        if cal.links().next().is_some() {
            tang_android_bridge::calendar::configure(cal.refresh_h);
        }
        if w.enabled && w.has_place() {
            tang_android_bridge::lowdown::configure_weather(true, &tang_core::weather::forecast_url(&w), w.refresh_h);
        }
        if !feed { return }
        tang_android_bridge::feed::configure_job(true);
        let db = tang_android_bridge::feed::dir(&actions::files_dir()).join("feed.db");
        // Smart off (never opted in, turned off, or Feed reset "Start over"): cancel SmartJob.
        let smart = tang_feed::store::Store::open(&db).is_ok_and(|s| tang_feed::prefs::Prefs::load(&s).smart_topics);
        tang_android_bridge::feed::configure_smart_job(smart);
    });
}

/// A folder face `size` across in the current icon shape: an outline of
/// `edge` with a `fill` face inset 2 px, children centred and clipped.
pub(crate) fn folder_face_box(size: f32, edge: gpui::Rgba, fill: gpui::Rgba, face: AnyElement) -> gpui::Div {
    let inner = (size - 4.0).max(0.0);
    let body = tang_ui::icon_fill(div().relative().size(px(inner)), inner, fill);
    let body = tang_ui::icon_shaped(body, inner).flex().items_center().justify_center().overflow_hidden().child(face);
    // Under the paper look the raised tile is the edge; no dark outline.
    let edge = if tang_ui::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed) { fill } else { edge };
    tang_ui::icon_fill(div().relative().size(px(size)), size, edge).flex().items_center().justify_center().child(body)
}

/// Cell styling a grid lays on a tile's own box (see `LauncherView::tile_in`): (box, tile opacity) → box.
type CellFx = Box<dyn FnOnce(gpui::Stateful<gpui::Div>, f32) -> gpui::Stateful<gpui::Div>>;

/// Lowdown smarts on resume (ROADMAP Phase 9). READ_CALENDAR revoked → `lowdown.db`, snapshot and
/// cache deleted. Smart topics on and the feed on → write today's snapshot and return the cache;
/// otherwise no cache, so the Lowdown is exactly the template output.
fn lowdown_smart_resume(files: &std::path::Path, f: &tang_core::lowdown::Facts, feed_on: bool) -> Option<tang_feed::lowdown_smart::Cache> {
    use tang_feed::lowdown_smart as ls;
    if tang_android_bridge::lowdown::calendar_allowed() == Some(false) {
        if ls::db_path(files).exists() || ls::snapshot_path(files).exists() { ls::forget(files) }
        return None;
    }
    if !feed_on || !tang_feed::smart::installed(&tang_android_bridge::feed::dir(files)) { return None }
    let snap: Vec<ls::SnapEvent> = f.day.iter()
        .filter(|e| !e.self_status.is_rejected() && e.id > 0)
        .map(|e| ls::SnapEvent {
            calendar_id: e.calendar_id.clone(), event_id: e.id,
            // Back to UTC seconds: `Instant`s are local wall-clock.
            begin: e.start.secs - (f.now.secs - now() as i64),
            end: e.end.map_or(0, |x| x.secs - (f.now.secs - now() as i64)),
            title: e.title.clone(), location: e.location.clone(),
        })
        .collect();
    if ls::read_snapshot(files) != snap { let _ = ls::write_snapshot(files, &snap); }
    ls::read_cache(files)
}

/// Day sheet rows: today's events that haven't ended (all-day first, then by start), at most 8.
fn day_sheet_rows(f: &tang_core::lowdown::Facts) -> Vec<&tang_core::lowdown::Event> {
    let now = f.now.secs;
    let end_of_day = (now.div_euclid(86_400) + 1) * 86_400;
    let mut v: Vec<_> = f.day_events().iter().filter(|e| !e.self_status.is_rejected() && e.start.secs < end_of_day && e.end.map_or(e.start.secs + 3600, |x| x.secs) > now).collect();
    v.sort_by_key(|e| (!e.all_day, e.start.secs));
    v.truncate(8);
    v
}

/// "Not this thang" mutes live in `files/lowdown-mutes.txt`, one per line: `day\tE\tid` or
/// `day\tK\tKind`, day = local day number. Only today's lines count; older ones are dropped on write.
const LOWDOWN_MUTES: &str = "lowdown-mutes.txt";

fn lowdown_mutes_today(files: &std::path::Path, now_local: i64) -> Vec<tang_core::lowdown::MuteKey> {
    use tang_core::lowdown::{kind_name, MuteKey};
    let day = now_local.div_euclid(86_400).to_string();
    std::fs::read_to_string(files.join(LOWDOWN_MUTES)).unwrap_or_default().lines().filter_map(|l| {
        let p: Vec<&str> = l.split('\t').collect();
        if p.len() != 3 || p[0] != day { return None }
        match p[1] {
            "E" => p[2].parse().ok().map(MuteKey::Event),
            "K" => kind_name(p[2]).map(MuteKey::Kind),
            _ => None,
        }
    }).collect()
}

fn lowdown_mute_add(files: &std::path::Path, now_local: i64, k: &tang_core::lowdown::MuteKey) {
    use tang_core::lowdown::MuteKey;
    let day = now_local.div_euclid(86_400).to_string();
    let mut lines: Vec<String> = std::fs::read_to_string(files.join(LOWDOWN_MUTES)).unwrap_or_default().lines()
        .filter(|l| l.split('\t').next() == Some(day.as_str())).map(str::to_owned).collect();
    lines.push(match k { MuteKey::Event(id) => format!("{day}\tE\t{id}"), MuteKey::Kind(n) => format!("{day}\tK\t{n}") });
    lines.dedup();
    let _ = std::fs::write(files.join(LOWDOWN_MUTES), lines.join("\n") + "\n");
}

#[cfg(test)]
mod lowdown_mute_tests {
    use tang_core::lowdown::MuteKey;
    #[test]
    fn reminder_at_leave_by_or_ten_before() {
        use tang_core::lowdown::{Event, Facts, Instant, SelfStatus};
        let ev = |id, start, loc: Option<&str>| Event { title: format!("E{id}"), start: Instant { secs: start }, time_range: String::new(), location: loc.map(str::to_owned), id, colour: None, end: None, all_day: false, calendar_id: "dev-1".into(), self_status: SelfStatus::None };
        let now = 20_000 * 86_400 + 9 * 3600;
        let mut f = Facts { now: Instant { secs: now }, date: String::new(), date_short: String::new(), date_long: String::new(), event: None, day: vec![ev(1, now + 3600, Some("Cafe"))], alarm: None, battery: None, weather: None };
        let (_, text) = super::next_reminder(&f, 15).unwrap();
        assert_eq!(text, "Leave for E1 at 9:45 AM");
        f.day = vec![ev(2, now + 3600, None)];
        assert_eq!(super::next_reminder(&f, 15).unwrap().1, "E2 at 10:00 AM");
        f.day = vec![ev(3, now + 300, None)];
        assert!(super::next_reminder(&f, 15).is_none(), "already inside the lead time");
    }

    #[test]
    fn mutes_last_today_only() {
        let d = std::env::temp_dir().join(format!("tang-mutes-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let t = 20_000 * 86_400 + 3600;
        super::lowdown_mute_add(&d, t, &MuteKey::Event(7));
        super::lowdown_mute_add(&d, t, &MuteKey::Kind("Battery"));
        assert_eq!(super::lowdown_mutes_today(&d, t + 60), vec![MuteKey::Event(7), MuteKey::Kind("Battery")]);
        assert!(super::lowdown_mutes_today(&d, t + 86_400).is_empty(), "gone tomorrow");
        super::lowdown_mute_add(&d, t + 86_400, &MuteKey::Event(9));
        assert_eq!(std::fs::read_to_string(d.join(super::LOWDOWN_MUTES)).unwrap().lines().count(), 1, "yesterday dropped");
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// The screen-off reminder for the next timed, not declined event: at its leave-by time when it has
/// a place (start − buffer), else 10 min before it starts; None when that's already past.
/// Times are local wall-clock seconds in `Facts`; the alarm wants UTC ms.
fn next_reminder(f: &tang_core::lowdown::Facts, buffer_min: i64) -> Option<(i64, String)> {
    let e = f.day_events().iter().filter(|e| !e.all_day && !e.self_status.is_rejected() && e.start.secs > f.now.secs).min_by_key(|e| e.start.secs)?;
    let has_place = e.location.as_deref().is_some_and(|l| !l.trim().is_empty());
    let lead = if has_place && buffer_min > 0 { buffer_min } else { 10 };
    let at_local = e.start.secs - lead * 60;
    if at_local <= f.now.secs { return None }
    let utc_ms = (now() as i64 + (at_local - f.now.secs)) * 1000;
    let text = if has_place { format!("Leave for {} at {}", e.title, tang_core::lowdown::hhmm(tang_core::lowdown::Instant { secs: at_local })) } else { format!("{} at {}", e.title, tang_core::lowdown::hhmm(e.start)) };
    Some((utc_ms, text))
}
