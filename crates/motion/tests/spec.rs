//! docs/specs/motion-framework.md §10.
use tang_motion::*;

fn rk4(cfg: SpringCfg, mut x: f64, mut v: f64, target: f64, t: f64, h: f64) -> (f64, f64) {
    let (k, c, m) = (cfg.k as f64, cfg.c as f64, cfg.m as f64);
    let acc = |x: f64, v: f64| (-k * (x - target) - c * v) / m;
    let n = (t / h).round() as usize;
    for _ in 0..n {
        let (k1x, k1v) = (v, acc(x, v));
        let (k2x, k2v) = (v + 0.5 * h * k1v, acc(x + 0.5 * h * k1x, v + 0.5 * h * k1v));
        let (k3x, k3v) = (v + 0.5 * h * k2v, acc(x + 0.5 * h * k2x, v + 0.5 * h * k2v));
        let (k4x, k4v) = (v + h * k3v, acc(x + h * k3x, v + h * k3v));
        x += h / 6.0 * (k1x + 2.0 * k2x + 2.0 * k3x + k4x);
        v += h / 6.0 * (k1v + 2.0 * k2v + 2.0 * k3v + k4v);
    }
    (x, v)
}

fn cfgs() -> Vec<SpringCfg> {
    let mut v: Vec<SpringCfg> = [0.3f32, 0.7, 1.0, 1.5].iter().map(|z| SpringCfg::new(400.0, 2.0 * z * 20.0, 1.0)).collect();
    v.extend(tokens::ALL.iter().map(|t| t.1));
    v
}

#[test]
fn closed_form_vs_rk4() {
    for cfg in cfgs() {
        for ms in [5, 20, 50, 100, 200, 400] {
            let t = ms as f32 / 1000.0;
            let p = cfg.propagator(t);
            let (x, v) = p.apply(-100.0, 300.0);
            let (rx, rv) = rk4(cfg, -100.0, 300.0, 0.0, t as f64, 1e-5);
            let tol = |r: f64| 1e-4 * r.abs().max(1.0) + 2e-3;
            assert!(((x as f64) - rx).abs() < tol(rx), "{cfg:?} {ms}ms x {x} vs {rx}");
            assert!(((v as f64) - rv).abs() < tol(rv) * 10.0, "{cfg:?} {ms}ms v {v} vs {rv}");
        }
    }
}

/// Spring 0 → 100 dp stepped with dt from `dts`; x at sample times (ms) and settle time.
fn run(cfg: SpringCfg, mut dt_at: impl FnMut(usize) -> f32, samples: &[u32]) -> (Vec<f32>, f32) {
    let mut s = Spring::new(0.0f32, cfg, Unit::Dp);
    s.set_target(100.0);
    let (mut t, mut out, mut i, mut settle) = (0.0f32, vec![], 0usize, None);
    let mut si = 0;
    while t < 3.0 {
        let mut dt = dt_at(i);
        // Land exactly on sample times so we compare the same instant.
        if si < samples.len() {
            let st = samples[si] as f32 / 1000.0;
            if t + dt >= st {
                dt = st - t;
            }
        }
        s.step(dt, 1.0);
        t += dt;
        i += 1;
        if si < samples.len() && (t - samples[si] as f32 / 1000.0).abs() < 1e-6 {
            out.push(s.get());
            si += 1;
        }
        if !s.is_moving() && settle.is_none() {
            settle = Some(t);
        }
    }
    (out, settle.unwrap())
}

#[test]
fn framerate_independent() {
    let samples = [50, 100, 200, 400];
    for (_, cfg) in tokens::ALL {
        let (base, base_settle) = run(cfg, |_| 1.0 / 60.0, &samples);
        for hz in [90.0f32, 120.0, 144.0] {
            let (x, settle) = run(cfg, |_| 1.0 / hz, &samples);
            for (a, b) in base.iter().zip(&x) {
                assert!((a - b).abs() < 1e-3 * 100.0_f32.max(1.0) / 100.0 + 1e-3, "{cfg:?} {hz}: {a} vs {b}");
            }
            assert!((settle - base_settle).abs() <= 1.0 / 60.0 + 1e-4, "{cfg:?} settle {settle} vs {base_settle}");
        }
        // ±30 % jitter around 120 Hz.
        let mut seed = 7u32;
        let (x, _) = run(cfg, |_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (1.0 / 120.0) * (0.7 + 0.6 * (seed >> 8) as f32 / (1u32 << 24) as f32)
        }, &samples);
        for (a, b) in base.iter().zip(&x) {
            assert!((a - b).abs() < 2e-3, "{cfg:?} jitter: {a} vs {b}");
        }
    }
}

#[test]
fn identical_endpoints_all_rates() {
    for (_, cfg) in tokens::ALL {
        for hz in [60.0f32, 90.0, 120.0, 144.0] {
            let mut s = Spring::new(0.0f32, cfg, Unit::Dp);
            s.set_target(37.5);
            for _ in 0..(hz as usize * 3) {
                s.step(1.0 / hz, 1.0);
            }
            assert_eq!(s.get(), 37.5);
            assert!(!s.is_moving());
        }
    }
}

#[test]
fn retarget_velocity_continuous() {
    let mut s = Spring::new(0.0f32, tokens::PAGE, Unit::Progress);
    s.set_target(1.0);
    s.step(0.05, 1.0);
    let (x, v) = (s.get(), s.velocity());
    s.set_target(-1.0);
    assert_eq!((s.get(), s.velocity()), (x, v));
    s.with(tokens::CLOSE);
    assert_eq!((s.get(), s.velocity()), (x, v));
    // Next tiny step continues the same direction.
    s.step(1e-4, 1.0);
    assert!(s.get() > x);
}

#[test]
fn hold_release_handoff() {
    let mut s = Spring::new(0.0f32, tokens::PAGE, Unit::Dp);
    let mut t = 0i64;
    let step = 1_000_000_000 / 240;
    for i in 0..48 {
        t = i * step;
        s.hold(i as f32 * 1000.0 / 240.0, t);
    }
    let x = s.get();
    s.release(500.0, t + 2_000_000);
    assert_eq!(s.get(), x, "x continuous");
    let v = s.velocity();
    assert!((v - 1000.0).abs() < 30.0, "v {v}");

    // Finger paused > 40 ms before lift: no fling.
    let mut s = Spring::new(0.0f32, tokens::PAGE, Unit::Dp);
    for i in 0..10 {
        s.hold(i as f32 * 4.0, i * step);
    }
    s.release(0.0, 9 * step + 60_000_000);
    assert_eq!(s.velocity(), 0.0);
}

#[test]
fn pan_value_tracks_finger_exactly() {
    let mut a = Animator::new();
    let r = a.spring(0.0f32, tokens::PAGE, Unit::Dp);
    let mut pan = PanValue::new(r);
    pan.down(&mut a, 0);
    let step = 1_000_000_000 / 240;
    for i in 1..20 {
        pan.moved(&mut a, i as f32 * 5.0, i * step);
        a.tick_dt(i as u64, 1.0 / 120.0, &MotionEnv::default());
        assert_eq!(a.get(r), i as f32 * 5.0, "no lag under the finger");
    }
    let mut seen_v = 0.0;
    pan.up(&mut a, 19 * step + 1_000_000, |_, v| {
        seen_v = v;
        0.0
    });
    assert!(seen_v > 1000.0, "{seen_v}");
    assert!(a.velocity(r) > 1000.0);
}

#[test]
fn stall_cap() {
    let mut c = FrameClock::new();
    let iv = 8_333_333;
    let st = |i: u64| FrameStamp { vsync_ns: i as i64 * iv, present_ns: None, interval_ns: iv, frame_index: i };
    // Wake frame, then one trusted frame, then the stall.
    c.begin_frame(st(1));
    c.report(1);
    assert!(c.end_frame());
    c.begin_frame(st(2));
    c.report(1);
    assert!(c.end_frame());
    c.begin_frame(FrameStamp { vsync_ns: 2_000_000_000, frame_index: 3, ..st(3) });
    assert_eq!(c.dt(), STALL_CAP);
    c.report(1);
    c.end_frame();
    c.begin_frame(FrameStamp { vsync_ns: 2_000_000_000 + iv, frame_index: 4, ..st(4) });
    assert!((c.dt() - 1.0 / 120.0).abs() < 1e-5);
}

#[test]
fn first_frame_after_idle_is_one_interval() {
    let mut c = FrameClock::new();
    let iv = 11_111_111; // 90 Hz
    c.begin_frame(FrameStamp { vsync_ns: 0, present_ns: None, interval_ns: iv, frame_index: 1 });
    assert!(!c.end_frame());
    c.begin_frame(FrameStamp { vsync_ns: 5_000_000_000, present_ns: None, interval_ns: iv, frame_index: 2 });
    assert!((c.dt() - 1.0 / 90.0).abs() < 1e-5);
    assert!((c.refresh_hz() - 90.0).abs() < 0.1);
}

/// A render off a notify after idle reuses the last (old) vsync; the next real
/// vsync must not read as a stall, or an entrance started there lands in one step.
#[test]
fn frame_after_stale_wake_is_one_interval() {
    let mut c = FrameClock::new();
    let iv = 8_333_333;
    c.begin_frame(FrameStamp { vsync_ns: 0, present_ns: None, interval_ns: iv, frame_index: 1 });
    assert!(!c.end_frame());
    // Wake frame with a stale stamp (1 s old), starts an animation.
    c.begin_frame(FrameStamp { vsync_ns: 1_000_000_000, present_ns: None, interval_ns: iv, frame_index: 2 });
    c.report(1);
    assert!(c.end_frame());
    // Next vsync is "now", 3 s on: still one interval.
    c.begin_frame(FrameStamp { vsync_ns: 4_000_000_000, present_ns: None, interval_ns: iv, frame_index: 3 });
    assert!((c.dt() - 1.0 / 120.0).abs() < 1e-5);
    c.report(1);
    c.end_frame();
    c.begin_frame(FrameStamp { vsync_ns: 4_000_000_000 + iv, present_ns: None, interval_ns: iv, frame_index: 4 });
    assert!((c.dt() - 1.0 / 120.0).abs() < 1e-5);
}

#[test]
fn settle_energy() {
    for scale_eps in [1.0f32, 2.625] {
        let _ = scale_eps;
        for (_, cfg) in tokens::ALL {
            for unit in [Unit::Dp, Unit::Progress, Unit::Alpha] {
                let mut s = Spring::new(0.0f32, cfg, unit);
                s.set_target(if unit == Unit::Dp { 300.0 } else { 1.0 });
                let mut t = 0.0;
                while s.is_moving() {
                    s.step(1.0 / 120.0, 1.0);
                    t += 1.0 / 120.0;
                    assert!(t < 3.0, "{cfg:?} {unit:?} never rests");
                }
                assert_eq!(s.get(), s.target());
                assert_eq!(s.velocity(), 0.0);
            }
        }
    }
}

#[test]
fn presence_lifecycle() {
    let mut a = Animator::new();
    let env = MotionEnv::default();
    let mut p = Presence::new(&mut a, Transition::Rise(16.0), false);
    assert_eq!(p.state(&a), PresenceState::Gone);
    assert!(!p.mounted(&a));
    p.show(&mut a);
    assert_eq!(p.state(&a), PresenceState::Entering);
    let mut f = 0;
    for _ in 0..6 {
        f += 1;
        a.tick_dt(f, 1.0 / 120.0, &env);
    }
    let v_before = a.velocity(p.p);
    p.hide(&mut a);
    assert_eq!(p.state(&a), PresenceState::Exiting);
    assert_eq!(a.velocity(p.p), v_before, "velocity preserved on reversal");
    while a.is_moving(p.p) {
        assert!(p.mounted(&a));
        f += 1;
        a.tick_dt(f, 1.0 / 120.0, &env);
        // Show during exit: reverse without remount.
        if f == 12 {
            p.show(&mut a);
            assert!(p.mounted(&a));
            p.hide(&mut a);
        }
    }
    assert_eq!(p.state(&a), PresenceState::Gone);
    assert!(!p.mounted(&a));
    p.show(&mut a);
    while a.is_moving(p.p) {
        f += 1;
        a.tick_dt(f, 1.0 / 120.0, &env);
    }
    assert_eq!(p.state(&a), PresenceState::Shown);
}

#[test]
fn reduce_motion_never_cuts() {
    let presets = [
        Transition::Fade,
        Transition::Slide(Dir::Left, 24.0),
        Transition::Rise(16.0),
        Transition::GrowFrom { anchor: Rect::new(10.0, 10.0, 48.0, 48.0), to: Rect::new(0.0, 0.0, 300.0, 400.0) },
        Transition::Scale(0.6),
        Transition::CollapseHeight,
        Transition::Scrim(0.55),
    ];
    let full = MotionEnv::default();
    for env in [MotionEnv::new(true, 0.0), MotionEnv::new(true, 1.0), MotionEnv::new(false, 0.0)] {
        for t in presets {
            let dur = |env: &MotionEnv| {
                let mut a = Animator::new();
                let mut p = Presence::new(&mut a, t, false);
                p.show(&mut a);
                let mut n = 0u64;
                let mut first = None;
                while a.tick_dt(n + 1, 1.0 / 120.0, env) > 0 {
                    n += 1;
                    first.get_or_insert(a.get(p.p));
                    assert!(n < 1000);
                }
                (n + 1, first.unwrap_or(1.0))
            };
            let (base, _) = dur(&full);
            let (n, first) = dur(&env);
            assert!(n >= 2, "{t:?} {env:?} cut: {n} frames");
            assert!(first > 0.0 && first < 1.0, "{t:?} first frame {first} is an endpoint");
            assert!(n as f32 <= base as f32 * 0.5 + 2.0, "{t:?} {env:?}: {n} vs base {base}");
        }
    }
    assert_eq!(MotionEnv::new(true, 1.0).distance_scale(), 0.5);
}

#[test]
fn no_idle_frames() {
    let mut c = FrameClock::new();
    let mut a = Animator::new();
    let env = MotionEnv::default();
    let r = a.spring(0.0f32, tokens::FADE, Unit::Alpha);
    a.set_target(r, 1.0);
    let iv = 8_333_333;
    let mut i = 0u64;
    loop {
        i += 1;
        c.begin_frame(FrameStamp { vsync_ns: i as i64 * iv, present_ns: None, interval_ns: iv, frame_index: i });
        let m = a.tick(&c, &env);
        c.report(m);
        if !c.end_frame() {
            break;
        }
        assert!(i < 200);
    }
    assert_eq!(a.get(r), 1.0);
    assert!(!c.wants_frame());
    // Ticking again changes nothing and asks for nothing.
    i += 1;
    c.begin_frame(FrameStamp { vsync_ns: i as i64 * iv, present_ns: None, interval_ns: iv, frame_index: i });
    assert_eq!(a.tick(&c, &env), 0);
    assert!(!c.end_frame());
}

#[test]
fn tick_idempotent_per_frame() {
    let mut a = Animator::new();
    let env = MotionEnv::default();
    let r = a.spring(0.0f32, tokens::PAGE, Unit::Progress);
    a.set_target(r, 1.0);
    a.tick_dt(1, 0.01, &env);
    let x = a.get(r);
    a.tick_dt(1, 0.01, &env);
    assert_eq!(a.get(r), x);
}

#[test]
fn stagger_cap() {
    let s = Stagger::default();
    assert_eq!(s.delay(20), s.delay(8));
    assert!((s.delay(8) - 0.192).abs() < 1e-6);
}

#[test]
fn sampled_easing_shim_matches_gpui() {
    for (_, cfg) in tokens::ALL {
        let ours = sampled_easing(cfg, 0.001);
        let (dur, ease) = gpui::sampled_easing(gpui::SpringConfig::new(cfg.k, cfg.c, cfg.m), 0.001);
        assert!((ours.settle - dur.as_secs_f32()).abs() < 2e-3, "{cfg:?} settle {} vs {:?}", ours.settle, dur);
        for i in 0..=50 {
            let x = i as f32 / 50.0;
            // Same instant in seconds (durations may differ by < 2 ms at the tail).
            let t = x * dur.as_secs_f32();
            let a = ours.since(t, 1.0).0;
            let b = ease(x);
            assert!((a - b).abs() < 2e-3, "{cfg:?} x={x}: {a} vs {b}");
        }
    }
}

#[test]
fn sampled_cached_computes_once() {
    let cfg = SpringCfg::new(123.0, 17.0, 1.0);
    let a = tang_motion::sampled::cached(cfg);
    for _ in 0..1000 {
        assert_eq!(tang_motion::sampled::cached(cfg), a);
    }
    static S: Sampled = Sampled::new(SpringCfg::new(321.0, 30.0, 1.0));
    let p = S.get() as *const _;
    assert_eq!(S.get() as *const _, p);
}

#[test]
fn tween_interrupt_starts_from_current() {
    let mut t = Tween::new(0.0f32);
    t.to(1.0, 100, Easing::Linear);
    t.tick(0.05);
    let mid = t.get();
    t.to(0.0, 100, Easing::Linear);
    assert_eq!(t.get(), mid);
    t.tick(0.001);
    assert!(t.get() < mid && t.get() > 0.0);
}

#[test]
fn timeline_fires_once_in_order() {
    let mut tl = Timeline::new([(0.0, 'a'), (0.05, 'b'), (0.1, 'c')]);
    let mut got = String::new();
    tl.advance(0.06, |c| got.push(c));
    tl.advance(0.5, |c| got.push(c));
    tl.advance(0.5, |c| got.push(c));
    assert_eq!(got, "abc");
    assert!(!tl.is_running());
}

#[test]
fn animated_list_flip_and_exit() {
    let mut a = Animator::new();
    let env = MotionEnv::default();
    let mut l = AnimatedList::new(Transition::Rise(8.0), Stagger::default());
    l.sync(&mut a, &[1, 2, 3], true);
    for (i, k) in [1, 2, 3].iter().enumerate() {
        l.after_layout(&mut a, *k, Rect::new(0.0, i as f32 * 50.0, 100.0, 50.0));
    }
    // Reorder: 3 jumps to the top; its offset starts at old − new and springs to 0.
    l.after_layout(&mut a, 3, Rect::new(0.0, 0.0, 100.0, 50.0));
    let look = l.look(&a, 3, 1.0).unwrap();
    assert_eq!(look.dy, 100.0);
    // Remove 2: exits, stays mounted, then is dropped.
    l.sync(&mut a, &[3, 1], false);
    assert_eq!(l.rows().len(), 3);
    let mut f = 0;
    while l.rows().len() == 3 {
        f += 1;
        a.tick_dt(f, 1.0 / 120.0, &env);
        l.advance(&mut a, 1.0 / 120.0);
        assert!(f < 500);
    }
    assert!(l.rows().iter().all(|r| r.key != 2));
    // Insert staggers.
    l.sync(&mut a, &[3, 1, 7, 8], false);
    let d: Vec<f32> = l.rows().iter().filter(|r| r.key >= 7).map(|r| r.delay).collect();
    assert_eq!(d, vec![0.0, 0.024]);
}

#[test]
fn shared_element_flies_and_retargets() {
    let mut a = Animator::new();
    let env = MotionEnv::default();
    let from = Rect::new(10.0, 600.0, 56.0, 56.0);
    let mut s = SharedElement::new(&mut a, from, 28.0, tokens::PAGE);
    s.fly(&mut a, Some(from), Rect::new(40.0, 200.0, 320.0, 360.0), 24.0, tokens::PAGE);
    assert!(s.in_flight(&a));
    for f in 1..10 {
        a.tick_dt(f, 1.0 / 120.0, &env);
    }
    let v = a.velocity(s.rect);
    s.retarget(&mut a, Rect::new(50.0, 220.0, 320.0, 360.0));
    assert_eq!(a.velocity(s.rect), v);
    let mut f = 10;
    while s.in_flight(&a) {
        f += 1;
        a.tick_dt(f, 1.0 / 120.0, &env);
    }
    assert_eq!(s.rect(&a), Rect::new(50.0, 220.0, 320.0, 360.0));
}

#[test]
fn rubber_band_asymptote() {
    let r = Rubber::new(0.0, 100.0, 48.0);
    assert_eq!(r.apply(50.0), 50.0);
    assert!(r.apply(1e6) < 148.0 && r.apply(1e6) > 147.0);
    assert!(r.apply(-1e6) > -48.0);
    assert!(r.apply(120.0) < r.apply(130.0));
}

#[test]
fn frame_stats_counts_drops() {
    let mut st = FrameStats::default();
    let iv = 8_333_333;
    for i in 0..100 {
        st.frame(if i % 25 == 0 { 2 * iv } else { iv }, iv);
    }
    let r = st.burst_end(iv).unwrap();
    assert_eq!(r.frames, 100);
    assert_eq!(r.dropped, 4);
    assert!(r.p99_ms > 16.0 && r.p50_ms < 8.4);
    assert_eq!(st.dropped(), 0);
}

#[test]
fn entrances_tokens_and_faster() {
    assert_eq!(tokens::CLOSE, SpringCfg::new(700.0, 53.0, 1.0));
    assert_eq!(tokens::GROW, SpringCfg::new(600.0, 50.0, 1.0));
    let f = tokens::CLOSE.faster(0.6);
    assert!((f.zeta() - tokens::CLOSE.zeta()).abs() < 1e-5);
    let (a, b) = (tokens::CLOSE.settle_time(0.001), f.settle_time(0.001));
    assert!((b / a - 0.6).abs() < 1e-3, "{a} {b}");
    // CLOSE and GROW never overshoot (heights, exits).
    for cfg in [tokens::CLOSE, tokens::GROW, tokens::FADE] {
        for i in 0..400 {
            assert!(cfg.response(i as f32 / 1000.0).0 <= 1.0 + 1e-5, "{cfg:?}");
        }
    }
}

fn run_presence(pat: Pattern, rm: bool) -> (u64, u64) {
    let env = MotionEnv::default();
    let mut a = Animator::new();
    let mut p = Presence::new(&mut a, pat, false);
    p.set(&mut a, true, rm);
    let mut f = 0u64;
    while a.tick_dt(f + 1, 1.0 / 120.0, &env) > 0 {
        f += 1;
        assert!(f < 500);
    }
    let inn = f + 1;
    p.set(&mut a, false, rm);
    assert!(!p.interactive(&a), "not interactive from the first exit frame");
    let start = f;
    while a.tick_dt(f + 2, 1.0 / 120.0, &env) > 0 {
        f += 1;
        assert!(p.mounted(&a));
    }
    assert!(!p.mounted(&a));
    (inn, f + 1 - start)
}

#[test]
fn patterns_exit_shorter_and_rm_path() {
    let pats = [
        Pattern::Push { dir: 1 },
        Pattern::Sheet,
        Pattern::Popover { anchor: Corner::TopRight },
        Pattern::Item,
        Pattern::Swap,
        Pattern::Toast,
        Pattern::Dot,
        Pattern::Ring,
        Pattern::Scrim(0.55),
        Pattern::Image,
    ];
    for pat in pats {
        let (i, o) = run_presence(pat, false);
        assert!(o <= i + 1, "{pat:?}: exit {o} frames vs enter {i}");
        // Budget to full rest (1e-3): LAUNCH's bouncy tail (Toast/Dot) runs ~0.95 s,
        // the rest stay under ~0.6 s. motion-entrances quotes looser 2 % settles.
        let cap = if matches!(pat, Pattern::Toast | Pattern::Dot) { 1.0 } else { 0.6 };
        assert!(i as f32 / 120.0 <= cap, "{pat:?} {i}");
        let (ri, ro) = run_presence(pat, true);
        // RM: α-only FADE ~120 ms in / ~80 ms out (± a few frames), never a cut.
        assert!((10..=19).contains(&ri), "{pat:?} rm in {ri}");
        assert!((6..=13).contains(&ro), "{pat:?} rm out {ro}");
        let l = pat.look(0.5, false, true, 1.0);
        assert_eq!((l.dx, l.dy, l.scale), (0.0, 0.0, 1.0), "{pat:?} rm is α only");
    }
}

#[test]
fn swap_keeps_two_values() {
    let env = MotionEnv::default();
    let mut a = Animator::new();
    let mut s = Swap::new(&mut a, 1u32);
    s.set(&mut a, 2, false);
    assert_eq!(s.items(&a, 1.0).map(|(v, _)| v).collect::<Vec<_>>(), vec![1, 2]);
    // A third value while the oldest is still visible retargets the newest
    // (2 had not appeared yet); dropping the visible 1 would pop it.
    s.set(&mut a, 3, false);
    assert_eq!(s.items(&a, 1.0).map(|(v, _)| v).collect::<Vec<_>>(), vec![1, 3]);
    for f in 1..200 {
        a.tick_dt(f, 1.0 / 120.0, &env);
        s.set(&mut a, 3, false);
    }
    assert_eq!(s.items(&a, 1.0).map(|(v, _)| v).collect::<Vec<_>>(), vec![3]);
}

#[test]
fn child_stagger_closed_form() {
    let env = MotionEnv::default();
    let mut a = Animator::new();
    let mut p = Presence::new(&mut a, Pattern::Sheet, false).staggered();
    p.set(&mut a, true, false);
    let dt = 1.0 / 120.0;
    let mut f = 0u64;
    // 30 ms in: child 0 has moved, child 2 (48 ms delay) has not.
    for _ in 0..4 {
        f += 1;
        a.tick_dt(f, dt, &env);
    }
    assert!(p.child_progress(&a, 0) > 0.0);
    assert_eq!(p.child_progress(&a, 2), 0.0);
    // Cap 8: child 20 starts with child 8.
    assert_eq!(p.child_progress(&a, 20), p.child_progress(&a, 8));
    // Children are monotone behind the parent on the way in.
    for _ in 0..10 {
        f += 1;
        a.tick_dt(f, dt, &env);
        assert!(p.child_progress(&a, 1) >= p.child_progress(&a, 3));
    }
    // Frames keep coming until the last child (8 x 24 ms behind) has settled.
    let mut frames = 0;
    while a.tick_dt(f + 1, dt, &env) > 0 {
        f += 1;
        frames += 1;
        assert!(frames < 200);
    }
    assert!((p.child_progress(&a, 8) - 1.0).abs() < 1e-3);
    // Reversal: no delay, every child follows the parent at once.
    p.set(&mut a, false, false);
    f += 1;
    a.tick_dt(f, dt, &env);
    p.set(&mut a, true, false);
    assert_eq!(p.child_progress(&a, 7), p.progress(&a));
    // Under reduce motion there is no stagger.
    let mut q = Presence::new(&mut a, Pattern::Sheet, false);
    q.set(&mut a, true, true);
    f += 1;
    a.tick_dt(f, dt, &env);
    assert_eq!(q.child_progress(&a, 5), q.progress(&a));
}

#[test]
fn list_exit_stagger() {
    let env = MotionEnv::default();
    let mut a = Animator::new();
    let mut l: PresenceList<u32> = PresenceList::new(Pattern::Item, Stagger::ENTER);
    l.sync(&mut a, &[1, 2, 3, 4, 5, 6], true);
    l.sync(&mut a, &[], false);
    // First removal starts now, the 6th waits 4 x 12 ms (cap 4).
    let r = l.rows();
    assert_eq!(r[0].exit_delay, 0.0);
    assert!((r[1].exit_delay - 0.012).abs() < 1e-6);
    assert!((r[5].exit_delay - 0.048).abs() < 1e-6);
    assert!(r[5].presence.is_shown());
    let dt = 1.0 / 120.0;
    let mut f = 0;
    for _ in 0..7 {
        f += 1;
        a.tick_dt(f, dt, &env);
        l.advance(&mut a, dt);
    }
    assert!(!l.rows()[5].presence.is_shown());
    // A row that comes back mid-exit reverses (no remount).
    l.sync(&mut a, &[6], false);
    assert!(l.rows().iter().find(|r| r.key == 6).unwrap().presence.is_shown());
    for _ in 0..200 {
        f += 1;
        a.tick_dt(f, dt, &env);
        l.advance(&mut a, dt);
    }
    assert_eq!(l.rows().len(), 1);
}

#[test]
fn text_swap_is_sequenced() {
    let env = MotionEnv::default();
    let mut a = Animator::new();
    let mut s = Swap::text(&mut a, "a");
    s.set(&mut a, "b", false);
    let mut f = 0;
    let mut saw_b = false;
    for _ in 0..120 {
        f += 1;
        a.tick_dt(f, 1.0 / 120.0, &env);
        s.set(&mut a, "b", false);
        let (v, l) = s.sequenced(&a, 1.0);
        if *v == "b" {
            // The incoming text starts from (near) α 0: no pop.
            if !saw_b {
                assert!(l.alpha < 0.2, "incoming starts at {}", l.alpha);
            }
            saw_b = true;
        } else {
            assert!(!saw_b, "never back to the old text");
        }
    }
    assert!(saw_b);
    assert!(!s.moving(&a));
}

#[test]
fn swap_third_value_never_drops_a_visible_text() {
    let env = MotionEnv::default();
    let mut a = Animator::new();
    let mut s = Swap::text(&mut a, 4u32);
    s.set(&mut a, 5, false);
    let mut f = 0;
    f += 1;
    a.tick_dt(f, 1.0 / 120.0, &env);
    s.set(&mut a, 5, false);
    let (v, l) = s.sequenced(&a, 1.0);
    assert_eq!(*v, 4);
    let before = l.alpha;
    assert!(before > 0.5);
    // 6 arrives while 4 is still visible: 4 keeps fading from where it was.
    s.set(&mut a, 6, false);
    f += 1;
    a.tick_dt(f, 1.0 / 120.0, &env);
    s.set(&mut a, 6, false);
    let (v, l) = s.sequenced(&a, 1.0);
    assert_eq!(*v, 4, "the visible value is not dropped");
    assert!(l.alpha <= before && before - l.alpha < 0.3, "{before} -> {}", l.alpha);
    // Then 6 (not 5) enters, and settles.
    let mut saw = Vec::new();
    for _ in 0..120 {
        f += 1;
        a.tick_dt(f, 1.0 / 120.0, &env);
        s.set(&mut a, 6, false);
        saw.push(*s.sequenced(&a, 1.0).0);
    }
    assert!(!saw.contains(&5));
    assert_eq!(*saw.last().unwrap(), 6);
    assert!(!s.moving(&a));
}
