//! App-owned IME queue and the Rust -> Java mirror sync
//! (docs/design/text-fields.md §4.1 fallback route, §5).
//!
//! Java's `InputProxy` reports full snapshots of its mirror (text, selection
//! and composing span in UTF-16 units) tagged with the op kind that caused
//! them, plus a few actions. The app drains them each frame.

use std::sync::Mutex;

/// One report from the Java mirror.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImeEvent {
    /// 0 composing, 1 commit / hardware edit, 2/3 delete surrounding,
    /// 4 DONE/BACK (blur), 5 selection, 6 finish composing, 7 other editor
    /// action (submit), 8 context menu item (`a` = `android.R.id.*`),
    /// 9 a Rust sync was applied (`a` = its generation; consumed by `drain`).
    pub kind: i32,
    /// Full mirror text (kinds 0-3, 5, 6); empty for actions.
    pub text: String,
    /// Selection start/end (UTF-16), or the action / menu id.
    pub a: i32,
    pub b: i32,
    /// Composing span (UTF-16), `-1` when none.
    pub comp: (i32, i32),
    /// Java's monotonically increasing op counter.
    pub seq: i32,
}

impl ImeEvent {
    pub fn is_snapshot(&self) -> bool {
        matches!(self.kind, 0 | 1 | 2 | 3 | 5 | 6)
    }
    pub fn composing(&self) -> Option<(usize, usize)> {
        (self.comp.0 >= 0 && self.comp.1 > self.comp.0).then(|| (self.comp.0 as usize, self.comp.1 as usize))
    }
}

/// `android.R.id` context-menu ids carried by kind 8.
pub mod menu_id {
    pub const SELECT_ALL: i32 = 0x0102_001f;
    pub const CUT: i32 = 0x0102_0020;
    pub const COPY: i32 = 0x0102_0021;
    pub const PASTE: i32 = 0x0102_0022;
}

static QUEUE: Mutex<Vec<ImeEvent>> = Mutex::new(Vec::new());

/// Rust -> Java sync generations: the last one sent and the last one Java
/// confirmed applying (kind 9). While they differ, every snapshot in the
/// queue was taken from a mirror the pending sync is about to overwrite, so
/// applying it would revert the Rust edit (a cut, paste, caret tap).
struct Gens {
    sent: i32,
    applied: i32,
}
static GENS: Mutex<Gens> = Mutex::new(Gens { sent: 0, applied: 0 });

/// Kind 9: Java applied the sync of generation `a`.
pub const KIND_SYNCED: i32 = 9;

pub fn push(e: ImeEvent) {
    QUEUE.lock().unwrap().push(e);
}

/// Take queued reports in order, dropping snapshots taken before Java applied
/// the latest Rust sync (they describe a mirror state that no longer exists).
pub fn drain() -> Vec<ImeEvent> {
    let evs = {
        let mut q = QUEUE.lock().unwrap();
        if q.is_empty() {
            return Vec::new();
        }
        std::mem::take(&mut *q)
    };
    let mut g = GENS.lock().unwrap();
    let mut out = Vec::with_capacity(evs.len());
    for e in evs {
        if e.kind == KIND_SYNCED {
            g.applied = g.applied.max(e.a);
        } else if e.is_snapshot() && g.applied < g.sent {
            continue;
        } else {
            out.push(e);
        }
    }
    out
}

/// Drop reports meant for the previous field (focus change). Nothing stale is
/// left to filter, so no sync is pending either.
pub fn clear() {
    #[cfg(not(target_os = "android"))]
    host::deactivate();
    QUEUE.lock().unwrap().clear();
    let mut g = GENS.lock().unwrap();
    g.applied = g.sent;
}

/// What Rust last sent to Java, for host tests.
#[cfg(not(target_os = "android"))]
pub static LAST_SYNC: Mutex<Option<(String, (i32, i32), (i32, i32), i32, bool, bool)>> = Mutex::new(None);

/// Make the Java mirror equal the focused field. `text_changed` restarts the
/// IME (its cached text is stale); `restart` restarts input even when the text
/// is unchanged (focus change). Java always applies it — Rust's state wins —
/// and confirms with a kind-9 report; snapshots older than that are dropped.
/// `sel` is (anchor, head) and may be reversed.
pub fn sync(text: &str, sel: (i32, i32), comp: (i32, i32), text_changed: bool, restart: bool) {
    let gen = {
        let mut g = GENS.lock().unwrap();
        g.sent += 1;
        g.sent
    };
    #[cfg(target_os = "android")]
    {
        use jni::objects::JValue;
        let r = crate::refs::call_bridge("imeSync", |env, cls| {
            let t = env.new_string(text).map_err(|e| e.to_string())?;
            env.call_static_method(
                cls,
                jni::jni_str!("imeSync"),
                jni::jni_sig!("(Ljava/lang/String;IIIIIZZ)V"),
                &[
                    JValue::Object(&t),
                    JValue::Int(sel.0),
                    JValue::Int(sel.1),
                    JValue::Int(comp.0),
                    JValue::Int(comp.1),
                    JValue::Int(gen),
                    JValue::Bool(text_changed),
                    JValue::Bool(restart),
                ],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        });
        if let Err(e) = r {
            log::warn!("imeSync: {e}");
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        *LAST_SYNC.lock().unwrap() = Some((text.to_string(), sel, comp, gen, text_changed, restart));
        host::apply_sync(text, sel, comp, gen);
    }
}

/// Desktop stand-in for Java's `InputProxy` mirror (crates/desktop): owns the
/// text, selection and composing span, applies keys like a hardware keyboard
/// on the phone, reports full snapshots, and acks every Rust sync (kind 9).
#[cfg(not(target_os = "android"))]
pub mod host {
    use super::{push, ImeEvent, KIND_SYNCED};
    use std::sync::Mutex;

    struct Mirror {
        text: String,
        /// UTF-16 (anchor, head).
        sel: (i32, i32),
        comp: (i32, i32),
        seq: i32,
        active: bool,
    }
    static M: Mutex<Mirror> = Mutex::new(Mirror { text: String::new(), sel: (0, 0), comp: (-1, -1), seq: 0, active: false });

    fn u16_to_byte(s: &str, u: i32) -> usize {
        let mut n = 0i32;
        for (i, ch) in s.char_indices() {
            if n >= u {
                return i;
            }
            n += ch.len_utf16() as i32;
        }
        s.len()
    }
    fn byte_to_u16(s: &str, b: usize) -> i32 {
        s[..b.min(s.len())].encode_utf16().count() as i32
    }

    /// The mirror runs only in the desktop runner (`TANG_HOST_IME=1`); unit
    /// tests drive the queue themselves, as Java would.
    fn enabled() -> bool {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var("TANG_HOST_IME").is_ok_and(|v| v == "1"))
    }

    pub(super) fn apply_sync(text: &str, sel: (i32, i32), comp: (i32, i32), gen: i32) {
        if !enabled() {
            return;
        }
        let mut m = M.lock().unwrap();
        m.text = text.to_string();
        m.sel = sel;
        m.comp = comp;
        m.active = true;
        m.seq += 1;
        push(ImeEvent { kind: KIND_SYNCED, text: String::new(), a: gen, b: 0, comp: (-1, -1), seq: m.seq });
    }

    /// The app cleared focus (`ime::clear`): stop taking keys.
    pub(super) fn deactivate() {
        M.lock().unwrap().active = false;
    }

    /// A field is focused and synced: keys go to the mirror.
    pub fn active() -> bool {
        M.lock().unwrap().active
    }

    fn snapshot(m: &mut Mirror, kind: i32) {
        m.seq += 1;
        push(ImeEvent { kind, text: m.text.clone(), a: m.sel.0, b: m.sel.1, comp: m.comp, seq: m.seq });
    }

    fn range(m: &Mirror) -> (usize, usize) {
        let (a, b) = (u16_to_byte(&m.text, m.sel.0), u16_to_byte(&m.text, m.sel.1));
        (a.min(b), a.max(b))
    }

    /// Typed text replaces the selection (kind 1 commit).
    pub fn commit(t: &str) {
        let mut m = M.lock().unwrap();
        if !m.active {
            return;
        }
        let (a, b) = range(&m);
        m.text.replace_range(a..b, t);
        let c = byte_to_u16(&m.text, a + t.len());
        m.sel = (c, c);
        m.comp = (-1, -1);
        snapshot(&mut m, 1);
    }

    /// Backspace (`forward` = Delete): the selection, else one char (kind 2).
    pub fn delete(forward: bool) {
        let mut m = M.lock().unwrap();
        if !m.active {
            return;
        }
        let (mut a, mut b) = range(&m);
        if a == b {
            if forward {
                b = m.text[a..].chars().next().map_or(a, |c| a + c.len_utf8());
            } else {
                a = m.text[..a].chars().next_back().map_or(a, |c| a - c.len_utf8());
            }
        }
        m.text.replace_range(a..b, "");
        let c = byte_to_u16(&m.text, a);
        m.sel = (c, c);
        m.comp = (-1, -1);
        snapshot(&mut m, 2);
    }

    /// Caret / selection move by `d` chars; `extend` keeps the anchor (kind 5).
    /// `to_edge`: Home / End.
    pub fn move_caret(d: i32, extend: bool, to_edge: bool) {
        let mut m = M.lock().unwrap();
        if !m.active {
            return;
        }
        let len = m.text.encode_utf16().count() as i32;
        let (lo, hi) = (m.sel.0.min(m.sel.1), m.sel.0.max(m.sel.1));
        let head = if to_edge {
            if d < 0 { 0 } else { len }
        } else if !extend && lo != hi {
            if d < 0 { lo } else { hi }
        } else {
            let b = u16_to_byte(&m.text, m.sel.1);
            let nb = if d < 0 { m.text[..b].chars().next_back().map_or(b, |c| b - c.len_utf8()) } else { m.text[b..].chars().next().map_or(b, |c| b + c.len_utf8()) };
            byte_to_u16(&m.text, nb)
        };
        m.sel = if extend { (m.sel.0, head) } else { (head, head) };
        snapshot(&mut m, 5);
    }

    /// Editor action (Enter → 7 submit) or DONE/BACK (4), or a context-menu id (8).
    pub fn action(kind: i32, a: i32) {
        let mut m = M.lock().unwrap();
        if !m.active {
            return;
        }
        m.seq += 1;
        push(ImeEvent { kind, text: String::new(), a, b: 0, comp: (-1, -1), seq: m.seq });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static SERIAL: Mutex<()> = Mutex::new(());

    #[test]
    fn queue_drains_in_order_and_clears() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        push(ImeEvent { kind: 1, text: "a".into(), a: 1, b: 1, comp: (-1, -1), seq: 1 });
        push(ImeEvent { kind: 5, text: "a".into(), a: 0, b: 0, comp: (-1, -1), seq: 2 });
        let d = drain();
        assert_eq!(d.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![1, 2]);
        assert!(drain().is_empty());
        assert!(d[0].is_snapshot() && d[0].composing().is_none());
        push(ImeEvent { kind: 4, text: String::new(), a: 0, b: 0, comp: (-1, -1), seq: 3 });
        clear();
        assert!(drain().is_empty());
    }

    #[test]
    fn snapshots_before_a_sync_lands_are_dropped() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        push(ImeEvent { kind: 1, text: "x".into(), a: 1, b: 1, comp: (-1, -1), seq: 9 });
        assert_eq!(drain().len(), 1, "no sync pending: snapshots pass");
        let snap = |seq| ImeEvent { kind: 1, text: "old".into(), a: 3, b: 3, comp: (-1, -1), seq };
        sync("new", (0, 0), (-1, -1), true, false);
        let gen = LAST_SYNC.lock().unwrap().as_ref().unwrap().3;
        push(snap(10));
        push(ImeEvent { kind: 8, text: String::new(), a: menu_id::PASTE, b: 0, comp: (-1, -1), seq: 11 });
        push(ImeEvent { kind: KIND_SYNCED, text: String::new(), a: gen, b: 0, comp: (-1, -1), seq: 12 });
        push(snap(13));
        let d = drain();
        assert_eq!(d.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![11, 13]);
    }
}
