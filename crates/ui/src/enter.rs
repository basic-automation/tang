//! "Nothing pops" (docs/specs/motion-entrances.md): the view-side half of
//! tang-motion's `Presence`.
//!
//! [`Fx`] is one surface's presence plus the last value it was shown with, so
//! an overlay whose `Option` was cleared keeps drawing that snapshot until its
//! exit has played (mount = enter, unmount = exit). Owners keep an
//! `Animator` per view, call [`Fx::sync`] at the top of render **before**
//! `Animator::tick` (so a state change made by a handler starts this frame),
//! draw while [`Fx::mounted`], style with [`Fx::look`], and gate taps on
//! [`Fx::interactive`].

use gpui::{px, Rgba, Styled};
pub use tang_motion::{Animator, Corner, Look, MotionEnv, Pattern, Phase, Presence, PresenceList, Stagger, Swap};

/// Presence + the snapshot drawn during the exit.
#[derive(Debug)]
pub struct Fx<T> {
    pub p: Option<Presence>,
    pattern: Pattern,
    kept: Option<T>,
    stagger: bool,
}

impl<T: Clone> Fx<T> {
    pub const fn new(pattern: Pattern) -> Self {
        Fx { p: None, pattern, kept: None, stagger: false }
    }
    /// Children read [`child_look`](Self::child_look) (24 ms stagger, cap 8).
    pub const fn staggered(pattern: Pattern) -> Self {
        Fx { p: None, pattern, kept: None, stagger: true }
    }

    /// Target from the live value: `Some` enters (and refreshes the snapshot),
    /// `None` exits with the last snapshot still drawn. Returns true while
    /// anything is moving or drawn mid-exit (the caller reports it to the clock).
    pub fn sync(&mut self, a: &mut Animator, live: Option<&T>, rm: bool) -> bool {
        let visible = live.is_some();
        if let Some(v) = live {
            self.kept = Some(v.clone());
        }
        let p = match self.p.as_mut() {
            Some(p) => p,
            None if !visible => return false,
            None => {
                let p = Presence::new(a, self.pattern, false);
                self.p.insert(if self.stagger { p.staggered() } else { p })
            }
        };
        p.set(a, visible, rm);
        if !visible && !p.mounted(a) {
            // Gone: drop the snapshot and the slot.
            a.free(p.p);
            self.p = None;
            self.kept = None;
            return false;
        }
        !p.settled(a)
    }

    /// Change the pattern for the next entrance (e.g. the anchor corner).
    pub fn set_pattern(&mut self, pattern: Pattern) {
        self.pattern = pattern;
        if let Some(p) = self.p.as_mut() {
            p.pattern = pattern;
        }
    }

    pub fn mounted(&self) -> bool {
        self.p.is_some()
    }
    /// The value to draw (live while shown, the snapshot while exiting).
    pub fn drawn(&self) -> Option<&T> {
        self.kept.as_ref()
    }
    pub fn exiting(&self) -> bool {
        self.p.is_some_and(|p| !p.is_shown())
    }
    pub fn interactive(&self, a: &Animator) -> bool {
        self.p.is_some_and(|p| p.interactive(a))
    }
    pub fn progress(&self, a: &Animator) -> f32 {
        self.p.map_or(0.0, |p| p.progress(a))
    }
    /// Look of the surface; identity when not mounted.
    pub fn look(&self, a: &Animator, ds: f32) -> Look {
        self.p.map_or(Look::default(), |p| p.look(a, ds))
    }
    pub fn child_look(&self, a: &Animator, idx: usize, ds: f32) -> Look {
        self.p.map_or(Look::default(), |p| p.child_look(a, idx, ds))
    }
}

/// Fx over a plain flag (`settings_open`, `shape_picker`, …).
pub type Flag = Fx<()>;

impl Fx<()> {
    pub fn sync_flag(&mut self, a: &mut Animator, on: bool, rm: bool) -> bool {
        self.sync(a, on.then_some(&()), rm)
    }
}

/// Thread a layer's α into a colour (corollary 7: never rely on parent opacity
/// for text that overlaps another text layer).
pub fn fade(c: Rgba, alpha: f32) -> Rgba {
    Rgba { a: c.a * alpha.clamp(0.0, 1.0), ..c }
}

/// Paint-time translate + opacity for a wrapper (relative or absolute
/// element). gpui multiplies element opacity into its children's glyph and
/// quad colours; text layers that overlap in place are still sequenced by the
/// caller (draw the outgoing until α 0, then the incoming).
pub fn wrap<E: Styled>(el: E, l: &Look) -> E {
    let el = el.opacity(l.alpha.clamp(0.0, 1.0));
    if l.dx == 0.0 && l.dy == 0.0 {
        el
    } else {
        el.left(px(l.dx)).top(px(l.dy))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(a: &mut Animator, f: &mut u64, n: usize) {
        let env = MotionEnv::default();
        for _ in 0..n {
            *f += 1;
            a.tick_dt(*f, 1.0 / 120.0, &env);
        }
    }

    #[test]
    fn keeps_snapshot_until_gone() {
        let mut a = Animator::new();
        let mut f = 0;
        let mut fx: Fx<u32> = Fx::new(Pattern::Sheet);
        assert!(!fx.sync(&mut a, None, false));
        assert!(!fx.mounted());
        assert!(fx.sync(&mut a, Some(&7), false));
        run(&mut a, &mut f, 1);
        let l = fx.look(&a, 1.0);
        assert!(l.alpha > 0.0 && l.alpha < 1.0, "enters, not pops: {l:?}");
        run(&mut a, &mut f, 120);
        fx.sync(&mut a, Some(&7), false);
        assert!(fx.interactive(&a));
        // Cleared: still drawn (snapshot), not interactive, then gone.
        fx.sync(&mut a, None, false);
        assert_eq!(fx.drawn(), Some(&7));
        assert!(!fx.interactive(&a));
        run(&mut a, &mut f, 1);
        fx.sync(&mut a, None, false);
        assert!(fx.mounted());
        let l = fx.look(&a, 1.0);
        assert!(l.alpha > 0.0 && l.alpha < 1.0);
        for _ in 0..120 {
            run(&mut a, &mut f, 1);
            fx.sync(&mut a, None, false);
        }
        assert!(!fx.mounted());
        assert_eq!(fx.drawn(), None);
    }

    #[test]
    fn reduce_motion_fades_never_cuts() {
        let mut a = Animator::new();
        let mut f = 0;
        let mut fx = Flag::new(Pattern::Sheet);
        fx.sync_flag(&mut a, true, true);
        run(&mut a, &mut f, 1);
        let l = fx.look(&a, 1.0);
        assert!(l.alpha > 0.0 && l.alpha < 1.0);
        assert_eq!((l.dx, l.dy), (0.0, 0.0));
        // In by ~120 ms.
        run(&mut a, &mut f, 16);
        assert!(fx.look(&a, 1.0).alpha > 0.99);
    }

    #[test]
    fn fade_threads_alpha() {
        let c = Rgba { r: 1.0, g: 0.5, b: 0.0, a: 0.8 };
        assert_eq!(fade(c, 0.5).a, 0.4);
        assert_eq!(fade(c, 2.0).a, 0.8);
    }
}

/// motion-entrances §6 lint, enforcing: no new unwrapped mounts, overlay
/// clears without an exit, frame requests in listeners, reduce-motion cuts
/// or gpui reduce-flag reads (scripts/check-pops.sh, allowlist beside it).
#[cfg(test)]
#[test]
fn no_new_pops() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = std::process::Command::new("bash")
        .arg("scripts/check-pops.sh")
        .arg("--enforce")
        .env("QUIET_ALLOWED", "1")
        .current_dir(&root)
        .output()
        .expect("run scripts/check-pops.sh");
    assert!(out.status.success(), "new pops:\n{}", String::from_utf8_lossy(&out.stdout));
}

/// The lint itself: multi-line `.when(…, |d| {` mounts and `.then(||`
/// builders are caught; `lv` / `fx.` only count as whole identifiers.
#[cfg(test)]
#[test]
fn check_pops_catches_multiline_and_unanchored_tokens() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("check-pops-fixture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("fixture.rs"),
        r#"fn v() {
    let x = div()
        .when(self.layout.workspaces.len() > 1, |d| {
            let cur = self.current_ws();
            d.child(chips(cur))
        });
    let resolve = 1; // solve / involve must not exempt the next line
    let pill = (!selecting).then(|| {
        search_pill()
    });
    let ok = div().when(lv_x > 0.0, |d| d.child(a()));
}
"#,
    )
    .unwrap();
    let out = std::process::Command::new("bash")
        .arg("scripts/check-pops.sh")
        .env("POPS_APP_DIR", &dir)
        .env("QUIET_ALLOWED", "1")
        .current_dir(&root)
        .output()
        .expect("run scripts/check-pops.sh");
    let text = String::from_utf8_lossy(&out.stdout);
    let flagged: Vec<&str> = text.lines().filter(|l| l.starts_with("when") && l.contains("fixture.rs")).collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(flagged.iter().any(|l| l.contains(":3 ")), "multi-line .when not flagged:\n{text}");
    assert!(flagged.iter().any(|l| l.contains(":8 ")), ".then(|| builder not flagged:\n{text}");
    assert!(!flagged.iter().any(|l| l.contains(":11 ")), "an lv_ level must exempt:\n{text}");
}
