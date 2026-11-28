//! Tang motion framework (docs/specs/motion-framework.md).
//!
//! Layers, bottom up:
//! - [`spring`]: `SpringCfg` + exact closed-form propagator; `Spring<T>` keeps
//!   `(x, v, target)` so it can be retargeted, held and released at any time.
//! - [`tween`]: duration tweens for values without visible velocity (alpha, colour).
//! - [`sampled`]: stored-instant spring one-shots with the settle time cached.
//! - [`velocity`]: touch velocity from event timestamps.
//! - [`clock`]: one `FrameClock` per window: dt from vsync timestamps, stall
//!   cap, the single frame request. It never forces a refresh rate.
//! - [`animator`]: per-view slots ticked once per frame, read many times.
//! - [`presence`], [`transition`], [`gesture`], [`stagger`], [`list`], [`shared`]: presets.
//! - [`stats`]: debug frame counters (dropped, p95/p99) + perfetto markers.
//!
//! No gpui dependency by default so `launcher-core` can share the solver.

pub mod animatable;
pub mod animator;
pub mod clock;
pub mod env;
pub mod gesture;
pub mod list;
pub mod presence;
pub mod sampled;
pub mod shared;
pub mod spring;
pub mod stagger;
pub mod stats;
pub mod tokens;
pub mod transition;
pub mod tween;
pub mod velocity;

pub use animatable::{Animatable, Rect};
pub use animator::{Animator, SpringRef, TweenRef};
pub use clock::{FrameClock, FrameStamp, STALL_CAP};
pub use env::MotionEnv;
pub use gesture::{PanValue, Rubber};
pub use list::{AnimatedList, PresenceList};
pub use presence::{Phase, Presence, PresenceState, Swap};
pub use sampled::{sampled_easing, Sampled, SampledSpring};
pub use shared::SharedElement;
pub use spring::{Propagator, Spring, SpringCfg, Unit};
pub use stagger::{Keyframes, Stagger, Timeline};
pub use stats::{trace, BurstReport, FrameStats};
pub use transition::{crossfade, Corner, Dir, Look, Pattern, Transition};
pub use tween::{Easing, Tween};
pub use velocity::VelocityTracker;
