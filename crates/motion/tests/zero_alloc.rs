//! `tick()` never touches the heap (own binary: it installs a counting allocator).
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tang_motion::*;

struct Counting;
static ON: AtomicBool = AtomicBool::new(false);
static N: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ON.load(Ordering::Relaxed) {
            N.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if ON.load(Ordering::Relaxed) {
            N.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;

#[test]
fn zero_alloc_tick() {
    let mut a = Animator::with_capacity(96, 16);
    let env = MotionEnv::new(true, 0.7);
    let mut clock = FrameClock::new();
    let refs: Vec<_> = (0..64).map(|i| a.spring(0.0f32, tokens::ALL[i % 9].1, Unit::Dp)).collect();
    let tw: Vec<_> = (0..16).map(|_| a.tween(0.0f32)).collect();
    let mut list = AnimatedList::new(Transition::Rise(8.0), Stagger::default());
    let keys = [1u32, 2, 3, 4, 5];
    list.sync(&mut a, &keys, false);
    let mut tl = Timeline::new([(0.0, 0u8), (0.1, 1), (0.2, 2)]);
    let _ = sampled::cached(tokens::LIFT);
    let iv = 8_333_333i64;

    ON.store(true, Ordering::SeqCst);
    for f in 1..=1000u64 {
        if f % 200 == 1 {
            for (i, r) in refs.iter().enumerate() {
                a.set_target(*r, (f as f32 + i as f32) % 300.0);
            }
            for t in &tw {
                a.tween_to(*t, f as f32, 150, Easing::Standard);
            }
            tl.restart();
        }
        clock.begin_frame(FrameStamp { vsync_ns: f as i64 * iv, present_ns: None, interval_ns: iv, frame_index: f });
        let m = a.tick(&clock, &env);
        list.sync(&mut a, &keys, false);
        list.advance(&mut a, clock.dt());
        tl.advance(clock.dt(), |_| {});
        let _ = sampled::since(tokens::LIFT, f as f32 / 1000.0, 1.0);
        clock.report(m);
        clock.end_frame();
    }
    ON.store(false, Ordering::SeqCst);
    assert_eq!(N.load(Ordering::SeqCst), 0, "heap allocations during tick");
}
