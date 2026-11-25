//! Enter/exit presences of `LauncherView`'s overlays and pages
//! (docs/specs/motion-entrances.md). One `Animator` for the view, ticked by
//! the window `FrameClock`; every `Fx` is synced from state at the top of
//! render, before the tick, so a handler's change starts on this frame.

use tang_ui::enter::{Animator, Fx, MotionEnv};

use super::LauncherView;

/// Per-view motion state.
pub(crate) struct Motion {
    pub a: Animator,
    pub env: MotionEnv,
}

impl Motion {
    pub fn new() -> Self {
        Motion { a: Animator::with_capacity(64, 8), env: MotionEnv::default() }
    }
    /// Reduce-motion path (α only, 120 / 80 ms).
    pub fn rm(&self) -> bool {
        self.env.reduced()
    }
    pub fn ds(&self) -> f32 {
        self.env.distance_scale()
    }
}

impl LauncherView {
    /// Sync every presence from state, then tick. Returns values still moving.
    pub(crate) fn motion_frame(&mut self, reduce: bool) -> u32 {
        self.fx.env = MotionEnv::new(reduce || tang_ui::pill::reduce_motion(), self.anim_scale);
        let busy = self.sync_fx();
        let moving = self.fx.a.tick(&self.clock, &self.fx.env);
        moving + busy as u32
    }

    /// State -> presence targets. Grows one line per migrated site.
    fn sync_fx(&mut self) -> bool {
        let _ = Fx::<()>::new;
        false
    }
}
