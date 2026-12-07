//! Phone/desktop synth benchmark: `kokoro_bench DIR THREADS XNNPACK(0|1) SPIN(0|1) SPEED`.
//! Prints first-sentence latency and real-time factor over a fixed paragraph.
const TEXT: &[&str] = &[
    "We sent nearly two million AI prompts containing unique, trackable secrets to AI providers, then watched where those secrets surfaced.",
    "What we found revealed security breaches, prompt theft, and widespread failures to protect customer data.",
    "Over a five-month period from July through November 2026, we submitted approximately two million prompts containing unique URLs and canary token credentials to widely used AI services.",
    "Our investigation uncovered three significant findings.",
];
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let tune = tang_feed::voice_ort::Tuning { threads: a[2].parse().unwrap(), xnnpack: a[3] == "1", spin: a[4] == "1" };
    let speed: f32 = a[5].parse().unwrap();
    let t0 = std::time::Instant::now();
    let mut k = tang_feed::voice_ort::Kokoro::load_tuned(std::path::Path::new(&a[1]), tune).unwrap();
    let v = k.voice("af_heart").unwrap();
    let load = t0.elapsed().as_secs_f64();
    let _ = k.synth("Warm up.", &v, speed).unwrap();
    let (mut synth, mut audio, mut first) = (0.0, 0.0, 0.0);
    for (i, s) in TEXT.iter().enumerate() {
        let t = std::time::Instant::now();
        let pcm = k.synth(s, &v, speed).unwrap();
        let dt = t.elapsed().as_secs_f64();
        if i == 0 { first = dt }
        synth += dt;
        audio += pcm.len() as f64 / 24000.0;
    }
    println!("{tune:?} speed {speed}: load {load:.2}s first {first:.2}s  RTF {:.2}  ({audio:.1}s audio)", synth / audio);
}
