//! Keyed animated list: staggered insert, exit-then-collapse removal, and FLIP
//! reorder (layout applies at once, a translate offset springs from old to new).

use crate::animatable::Rect;
use crate::animator::{Animator, SpringRef};
use crate::presence::Presence;
use crate::spring::Unit;
use crate::stagger::Stagger;
use crate::tokens;
use crate::transition::{Look, Pattern};

#[derive(Clone, Copy, Debug)]
pub struct Row<K> {
    pub key: K,
    pub presence: Presence,
    /// FLIP offset (dx, dy), springs to 0.
    pub offset: SpringRef<[f32; 2]>,
    pub last: Option<Rect>,
    /// Seconds still to wait before entering.
    pub delay: f32,
    /// Removed from the source list (exiting).
    pub leaving: bool,
    /// Seconds still to wait before the exit starts (batch-removal stagger).
    pub exit_delay: f32,
}

#[derive(Debug)]
pub struct AnimatedList<K: Copy + PartialEq> {
    rows: Vec<Row<K>>,
    pub enter: Pattern,
    pub stagger: Stagger,
    /// Batch removal: 12 ms, cap 4 (the only staggered exit).
    pub exit_stagger: Stagger,
}

impl<K: Copy + PartialEq> AnimatedList<K> {
    pub fn new(enter: impl Into<Pattern>, stagger: Stagger) -> Self {
        AnimatedList { rows: Vec::with_capacity(16), enter: enter.into(), stagger, exit_stagger: Stagger::EXIT }
    }

    pub fn rows(&self) -> &[Row<K>] {
        &self.rows
    }

    /// Diff against `keys`: new keys enter (staggered by their index among the
    /// new ones), missing keys exit then collapse. Unchanged keys: no work, no
    /// allocation. `initial` = mount at rest (first sync of an existing list).
    pub fn sync(&mut self, a: &mut Animator, keys: &[K], initial: bool) {
        let mut gone = 0usize;
        for r in self.rows.iter_mut() {
            let keep = keys.contains(&r.key);
            if !keep && !r.leaving {
                r.leaving = true;
                r.exit_delay = self.exit_stagger.delay(gone);
                gone += 1;
                if r.exit_delay <= 0.0 {
                    r.presence.hide(a);
                }
            } else if keep && r.leaving {
                // Came back mid-exit: reverse from where it is, no delay.
                r.leaving = false;
                r.exit_delay = 0.0;
                r.presence.show(a);
            }
        }
        let mut fresh = 0usize;
        for (i, k) in keys.iter().enumerate() {
            if self.rows.iter().any(|r| r.key == *k) {
                continue;
            }
            let presence = Presence::new(a, self.enter, initial);
            let offset = a.spring([0.0f32, 0.0], tokens::SLIDE, Unit::Dp);
            let delay = if initial { 0.0 } else { self.stagger.delay(fresh) };
            fresh += 1;
            let at = i.min(self.rows.len());
            self.rows.insert(at, Row { key: *k, presence, offset, last: None, delay, leaving: false, exit_delay: 0.0 });
        }
    }

    /// Per frame (after `Animator::tick`): start delayed entrances, drop rows
    /// whose exit finished. `dt` is scaled seconds. Returns rows still waiting.
    pub fn advance(&mut self, a: &mut Animator, dt: f32) -> u32 {
        let mut waiting = 0;
        for r in self.rows.iter_mut() {
            if r.leaving && r.exit_delay > 0.0 {
                r.exit_delay -= dt;
                if r.exit_delay <= 0.0 {
                    r.presence.hide(a);
                } else {
                    waiting += 1;
                }
                continue;
            }
            if r.leaving || r.presence.is_shown() {
                continue;
            }
            r.delay -= dt;
            if r.delay <= 0.0 {
                r.presence.show(a);
            } else {
                waiting += 1;
            }
        }
        let mut i = 0;
        while i < self.rows.len() {
            let r = self.rows[i];
            if r.leaving && r.exit_delay <= 0.0 && !r.presence.mounted(a) {
                a.free(r.presence.p);
                a.free(r.offset);
                self.rows.remove(i);
            } else {
                i += 1;
            }
        }
        waiting
    }

    /// FLIP: the row with `key` was laid out at `b`. If it moved, add the
    /// old − new offset (velocity is kept) and spring it back to 0.
    pub fn after_layout(&mut self, a: &mut Animator, key: K, b: Rect) {
        if let Some(r) = self.rows.iter_mut().find(|r| r.key == key) {
            if let Some(old) = r.last {
                let (dx, dy) = (old.x - b.x, old.y - b.y);
                if dx != 0.0 || dy != 0.0 {
                    let cur = a.get(r.offset);
                    let v = a.velocity(r.offset);
                    a.set_state(r.offset, [cur[0] + dx, cur[1] + dy], v);
                    a.set_target(r.offset, [0.0, 0.0]);
                }
            }
            r.last = Some(b);
        }
    }

    /// Look of the row: presence (entrance or collapse) plus FLIP offset.
    pub fn look(&self, a: &Animator, key: K, distance_scale: f32) -> Option<Look> {
        let r = self.rows.iter().find(|r| r.key == key)?;
        let mut l = r.presence.look(a, distance_scale);
        let o = a.get(r.offset);
        l.dx += o[0];
        l.dy += o[1];
        Some(l)
    }
}

/// motion-entrances name.
pub type PresenceList<K> = AnimatedList<K>;
