//! Desktop check: `cargo run -p tang-feed --features ort --example kitten_say -- DIR VOICE OUT.wav "text"` (SPEED env).
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t0 = std::time::Instant::now();
    let mut k = tang_feed::voice_ort::Kitten::load(std::path::Path::new(&a[1]), 2).unwrap();
    let v = k.voice(&a[2]).unwrap();
    println!("load {:.2}s  phonemes: {}", t0.elapsed().as_secs_f64(), k.phonemes(&a[4]));
    let sp: f32 = std::env::var("SPEED").ok().and_then(|x| x.parse().ok()).unwrap_or(1.0);
    let t1 = std::time::Instant::now();
    let mut all = vec![];
    for s in a[4].split_inclusive(['.', '!', '?']).filter(|s| !s.trim().is_empty()) { all.extend(k.synth(s.trim(), &v, sp).unwrap()) }
    let took = t1.elapsed().as_secs_f64();
    let secs = all.len() as f64 / 24000.0;
    std::fs::write(&a[3], tang_feed::voice::wav(&all)).unwrap();
    println!("audio {secs:.1}s in {took:.2}s  RTF {:.2}", took / secs);
}
