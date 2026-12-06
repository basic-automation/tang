//! Diagnostic: paint a 3×3-tile canvas across the timeline (4 steps per slot) as PNGs,
//! with paint times. `cargo run --release -p tang-radar --example radar_seq -- OUT LAT LON Z`
use tang_radar::{sources, http::Http, Radar, Ramp, TILE};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let out = a.get(1).cloned().unwrap_or(".".into());
    let (lat, lon, z): (f64, f64, u8) = (a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].parse().unwrap());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let r = Radar::new(sources::default_chain(None, None, lat, lon), Box::new(Http::default()));
    r.refresh(now);
    let tl = r.timeline(now);
    println!("slots {} now {}", tl.slots.len(), tl.now_index);
    for (i, s) in tl.slots.iter().enumerate() { println!("{i} t={:+} {:?} {:?}", (s.time - now) / 60, s.kind, s.picks.iter().map(|(i, _)| r.sources()[*i].id()).collect::<Vec<_>>()) }
    let ramp = Ramp::themed([60, 170, 80], [230, 200, 40], [220, 60, 50], [150, 70, 200], [150, 210, 255]);
    let (cx, cy) = tang_radar::tile_of(z, lon, lat);
    let n = 3usize;
    let steps = (tl.slots.len() - 1) * 4;
    for k in 0..=steps {
        let pos = k as f32 / 4.0;
        let t0 = std::time::Instant::now();
        let mut canvas = vec![30u8; n * TILE * n * TILE * 4];
        for ty in 0..n { for tx in 0..n {
            let t = r.frame(&tl, pos, z, cx + tx as u32 - 1, cy + ty as u32 - 1);
            let px = ramp.paint(&t);
            for j in 0..TILE { for i in 0..TILE {
                let s = (j * TILE + i) * 4; let d = ((ty * TILE + j) * n * TILE + tx * TILE + i) * 4;
                let al = px[s + 3] as u32;
                for c in 0..3 { canvas[d + c] = ((px[s + c] as u32 * al + 30 * (255 - al)) / 255) as u8 }
                canvas[d + 3] = 255;
            }}
        }}
        println!("pos {pos:.2} {} ms", t0.elapsed().as_millis());
        image::save_buffer(format!("{out}/f{k:03}.png"), &canvas, (n * TILE) as u32, (n * TILE) as u32, image::ExtendedColorType::Rgba8).unwrap();
    }
}
