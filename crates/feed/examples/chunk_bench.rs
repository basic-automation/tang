//! Read-aloud chunking benchmark: `chunk_bench DIR SPEED [MODE…]`.
//! Runs the app's pipeline for real (two workers, each its own Kokoro session) over a fixed
//! article, then plays the result back on paper at SPEED (stretch ≤ 2x, the rest made by the
//! voice, as ReadAloud does) and reports first-sound delay, stall time and real-time factor.
//! Modes: `sent` (one sentence per call), `para` (one paragraph per call), `hN` (first
//! sentence alone, then N sentences per call within a paragraph), `fN` (first sentence alone,
//! then N per call across paragraphs).
use std::sync::{Arc, Mutex};
use std::time::Instant;

const ARTICLE: &[&[&str]] = &[
    &[
        "The harbour town woke slowly that Tuesday, with fog still sitting on the water.",
        "Fishing boats came in late, their crews tired and quiet after a long night.",
        "By eight the market stalls were open, and the smell of coffee drifted along the quay.",
        "Nobody expected the council meeting to draw a crowd, but the hall was full by nine.",
    ],
    &[
        "The question on the table was simple: should the old ferry pier be repaired or torn down?",
        "Repairs would cost about four hundred thousand pounds and take two summers.",
        "Demolition was cheaper, yet it would end a crossing that families had used for a century.",
        "Several speakers held up photographs of grandparents waving from the same rail.",
        "Others pointed out that the pier had been closed for safety reasons twice in five years.",
    ],
    &[
        "After two hours the chair called for a short break.",
        "Outside, children chased gulls across the car park while their parents argued about money.",
        "When the meeting resumed, a local engineer offered a third option nobody had costed yet.",
        "She suggested rebuilding only the landing stage and leaving the rest as a viewing deck.",
    ],
    &[
        "The vote was close, but the compromise passed.",
        "Work is due to start in the spring, weather permitting.",
        "For now the ferry still runs on Saturdays, and the queue for the first crossing is already long.",
    ],
];

const MAX_STRETCH: f32 = 2.0;
const RATE: f64 = 24000.0;

fn chunks(mode: &str) -> Vec<String> {
    let paras: Vec<Vec<String>> = ARTICLE.iter().map(|p| p.iter().map(|s| s.to_string()).collect()).collect();
    let flat: Vec<String> = paras.concat();
    match mode {
        "sent" => flat,
        "para" => paras.iter().map(|p| p.join(" ")).collect(),
        m if m.starts_with('h') => {
            let n: usize = m[1..].parse().unwrap();
            let mut out = vec![flat[0].clone()];
            for (pi, p) in paras.iter().enumerate() {
                let rest = if pi == 0 { &p[1..] } else { &p[..] };
                for g in rest.chunks(n) { out.push(g.join(" ")) }
            }
            out
        }
        m if m.starts_with('f') => {
            let n: usize = m[1..].parse().unwrap();
            let mut out = vec![flat[0].clone()];
            for g in flat[1..].chunks(n) { out.push(g.join(" ")) }
            out
        }
        _ => panic!("mode {mode}"),
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(&a[1]);
    let speed: f32 = a[2].parse().unwrap();
    let modes: Vec<String> = if a.len() > 3 { a[3..].to_vec() } else { ["sent", "para", "h3", "h5", "f3", "f5"].iter().map(|s| s.to_string()).collect() };
    let synth_sp = (speed / MAX_STRETCH).max(1.0);
    let stretch = speed / synth_sp;
    // Two workers like ReadAloud (tang-synth, tang-synth-2), loaded and warmed once.
    let workers: Vec<Arc<Mutex<(tang_feed::voice_ort::Kokoro, Vec<f32>)>>> = (0..2).map(|_| {
        let k = tang_feed::voice_ort::Kokoro::load(&dir).unwrap();
        let v = k.voice("af_heart").unwrap();
        let w = Arc::new(Mutex::new((k, v)));
        { let mut g = w.lock().unwrap(); let (k, v) = &mut *g; let _ = k.synth("Warm up.", v, 1.0); }
        w
    }).collect();
    println!("speed {speed}x (voice {synth_sp}x, stretch {stretch}x)");
    for mode in &modes {
        let cs = chunks(mode);
        let n = cs.len();
        let done: Arc<Mutex<Vec<Option<(f64, f64)>>>> = Arc::new(Mutex::new(vec![None; n])); // (ready_at s, audio s)
        let next = Arc::new(Mutex::new(0usize));
        let t0 = Instant::now();
        let hs: Vec<_> = workers.iter().map(|w| {
            let (w, cs, done, next) = (w.clone(), cs.clone(), done.clone(), next.clone());
            std::thread::spawn(move || loop {
                let i = { let mut g = next.lock().unwrap(); let i = *g; *g += 1; i };
                if i >= cs.len() { break }
                let pcm = { let mut g = w.lock().unwrap(); let (k, v) = &mut *g; k.synth(&cs[i], v, synth_sp).unwrap() };
                done.lock().unwrap()[i] = Some((t0.elapsed().as_secs_f64(), pcm.len() as f64 / RATE));
            })
        }).collect();
        for h in hs { h.join().unwrap() }
        let total_compute = t0.elapsed().as_secs_f64();
        let d = done.lock().unwrap();
        // Play in order: each chunk starts when the last ends and it is ready; waits after the first are stalls.
        let (mut clock, mut stalls, mut stall_n, mut audio) = (0.0f64, 0.0f64, 0usize, 0.0f64);
        let first = d[0].unwrap().0;
        for (i, c) in d.iter().enumerate() {
            let (ready, secs) = c.unwrap();
            let play = secs / stretch as f64;
            if i == 0 { clock = ready } else if ready > clock { stalls += ready - clock; stall_n += 1; clock = ready }
            clock += play;
            audio += play;
        }
        println!("{mode:>5}: {n:>2} calls  first sound {first:.2}s  stalls {stall_n} / {stalls:.2}s  compute {total_compute:.1}s for {audio:.1}s heard  (RTF {:.2})", total_compute / audio);
    }
}
