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
    /// action (submit), 8 context menu item (`a` = `android.R.id.*`).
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

pub fn push(e: ImeEvent) {
    QUEUE.lock().unwrap().push(e);
}

pub fn drain() -> Vec<ImeEvent> {
    let mut q = QUEUE.lock().unwrap();
    if q.is_empty() {
        Vec::new()
    } else {
        std::mem::take(&mut *q)
    }
}

/// Drop reports meant for the previous field (focus change).
pub fn clear() {
    QUEUE.lock().unwrap().clear();
}

/// What Rust last sent to Java, for host tests.
#[cfg(not(target_os = "android"))]
pub static LAST_SYNC: Mutex<Option<(String, (i32, i32), (i32, i32), i32, bool, bool)>> = Mutex::new(None);

/// Make the Java mirror equal the focused field. `text_changed` restarts the
/// IME (its cached text is stale); `force` ignores `ack_seq` (focus change).
pub fn sync(text: &str, sel: (i32, i32), comp: (i32, i32), ack_seq: i32, text_changed: bool, force: bool) {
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
                    JValue::Int(ack_seq),
                    JValue::Bool(text_changed),
                    JValue::Bool(force),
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
        *LAST_SYNC.lock().unwrap() = Some((text.to_string(), sel, comp, ack_seq, text_changed, force));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_drains_in_order_and_clears() {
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
}
