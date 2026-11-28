//! Host microbenchmark: per-frame cost of tang-motion at worst-case load.
//!
//!   cargo run --release -p tang-motion --example bench
//!
//! Scenarios run 2000 frames at 120 Hz (8.33 ms budget) and report ns/frame
//! (mean, p99, worst) plus heap allocations counted inside the frame loop,
//! which must be 0. Host numbers are a floor: the phone's big cores are ~2–4×
//! slower, so the pass line is p99 < 2% of the frame budget (167 µs) on host.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;
use tang_motion::*;

struct Counting;
static ON: AtomicBool = AtomicBool::new(false);
static N: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ON.load(Ordering::Relaxed) { N.fetch_add(1, Ordering::Relaxed); }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { System.dealloc(p, l) }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if ON.load(Ordering::Relaxed) { N.fetch_add(1, Ordering::Relaxed); }
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;

const FRAMES: u64 = 2000;
const IV: i64 = 8_333_333;
const BUDGET_NS: f64 = 8_333_333.0;

fn report(name: &str, mut ns: Vec<u64>, allocs: usize) -> bool {
    ns.sort_unstable();
    let mean = ns.iter().sum::<u64>() as f64 / ns.len() as f64;
    let p99 = ns[ns.len() * 99 / 100];
    let worst = *ns.last().unwrap();
    let ok = allocs == 0 && (p99 as f64) < BUDGET_NS * 0.02;
    println!(
        "{:<34} mean {:>8.0} ns  p99 {:>8} ns  worst {:>8} ns  p99/budget {:>5.2}%  allocs {:>3}  {}",
        name, mean, p99, worst, 100.0 * p99 as f64 / BUDGET_NS, allocs,
        if ok { "PASS" } else { "FAIL" }
    );
    ok
}

/// Runs `frame` FRAMES times under the counting allocator, timing each call.
fn run(name: &str, mut frame: impl FnMut(u64, &mut FrameClock)) -> bool {
    let mut clock = FrameClock::new();
    let mut ns = Vec::with_capacity(FRAMES as usize);
    // Warm-up (propagator caches, sampled tables) outside the measurement.
    for f in 1..=10 {
        clock.begin_frame(FrameStamp { vsync_ns: f as i64 * IV, present_ns: None, interval_ns: IV, frame_index: f });
        frame(f, &mut clock);
        clock.end_frame();
    }
    N.store(0, Ordering::SeqCst);
    ON.store(true, Ordering::SeqCst);
    for f in 11..11 + FRAMES {
        let t = Instant::now();
        clock.begin_frame(FrameStamp { vsync_ns: f as i64 * IV, present_ns: None, interval_ns: IV, frame_index: f });
        frame(f, &mut clock);
        clock.end_frame();
        ns.push(t.elapsed().as_nanos() as u64);
    }
    ON.store(false, Ordering::SeqCst);
    report(name, ns, N.load(Ordering::SeqCst))
}

fn main() {
    let env = MotionEnv::new(false, 1.0);
    let mut all = true;

    // 1. 500 f32 springs, retargeted every 30 frames so most stay moving.
    {
        let mut a = Animator::with_capacity(512, 0);
        let r: Vec<_> = (0..500).map(|i| a.spring(0.0f32, tokens::ALL[i % tokens::ALL.len()].1, Unit::Dp)).collect();
        all &= run("500 springs f32", |f, c| {
            if f % 30 == 0 { for (i, s) in r.iter().enumerate() { a.set_target(*s, ((f as usize + i) % 400) as f32); } }
            let m = a.tick(c, &env);
            c.report(m);
        });
    }
    // 2. 500 Rect springs (4 lanes) — shared-element / FLIP worst case.
    {
        let mut a = Animator::with_capacity(512, 0);
        let r: Vec<_> = (0..500).map(|_| a.spring(Rect::default(), tokens::SETTLE, Unit::Dp)).collect();
        all &= run("500 springs Rect", |f, c| {
            if f % 30 == 0 {
                for (i, s) in r.iter().enumerate() {
                    let k = ((f as usize + i) % 300) as f32;
                    a.set_target(*s, Rect { x: k, y: k * 0.5, w: 48.0 + k, h: 48.0 });
                }
            }
            let m = a.tick(c, &env);
            c.report(m);
        });
    }
    // 3. Presence list of 200 rows, toggling 1/4 of them every 60 frames.
    {
        let mut a = Animator::with_capacity(1024, 0);
        let mut list = AnimatedList::new(Pattern::Item, Stagger::ENTER);
        let full: Vec<u32> = (0..200).collect();
        let part: Vec<u32> = (0..200).filter(|k| k % 4 != 0).collect();
        list.sync(&mut a, &full, true);
        all &= run("PresenceList 200 rows (sync+look)", |f, c| {
            let keys = if (f / 60) % 2 == 0 { &full } else { &part };
            list.sync(&mut a, keys, false);
            let m = a.tick(c, &env);
            list.advance(&mut a, c.dt());
            let mut acc = 0.0;
            for k in &full { if let Some(l) = list.look(&a, *k, 1.0) { acc += l.alpha; } }
            std::hint::black_box(acc);
            c.report(m);
        });
    }
    // 4. 500 Presences (enter/exit cycling) + their Look.
    {
        let mut a = Animator::with_capacity(512, 0);
        let mut p: Vec<_> = (0..500).map(|_| Presence::new(&mut a, Pattern::Sheet, false)).collect();
        all &= run("500 Presence + look", |f, c| {
            if f % 45 == 0 { let on = (f / 45) % 2 == 1; for x in p.iter_mut() { x.set(&mut a, on, false); } }
            let m = a.tick(c, &env);
            let mut acc = 0.0;
            for x in &p { acc += x.look(&a, 1.0).alpha; }
            std::hint::black_box(acc);
            c.report(m);
        });
    }
    // 5. Idle: 500 settled springs must cost ~nothing.
    {
        let mut a = Animator::with_capacity(512, 0);
        for i in 0..500 { a.spring(i as f32, tokens::LIFT, Unit::Dp); }
        all &= run("500 springs idle", |_, c| { let m = a.tick(c, &env); c.report(m); });
    }
    println!("{}", if all { "bench: PASS" } else { "bench: FAIL" });
    if !all { std::process::exit(1); }
}
