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
