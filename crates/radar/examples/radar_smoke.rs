//! Live check: refresh every keyless source, build the timeline, fetch and merge one
//! US tile for the latest observed and a forecast slot, write themed PNGs.
//! `cargo run -p tang-radar --example radar_smoke -- [outdir]`
use tang_radar::{sources, http::Http, Radar, Ramp, dbz, NO_DATA};
fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let r = Radar::new(sources::default_chain(std::env::var("RAINBOW_KEY").ok(), std::env::var("WEATHERAPI_KEY").ok(), 41.6, -93.6), Box::new(Http::default()));
    println!("sources answered: {}", r.refresh(now));
    for (s, h) in r.sources().iter().zip(r.health()) { println!("  {:<12} frames={:<3} err={:?}", s.id(), h.frames, h.last_error) }
    let tl = r.timeline(now);
    println!("slots: {} (observed {}, forecast {})", tl.slots.len(), tl.now_index, tl.slots.len() - tl.now_index);
    let ramp = Ramp::themed([180, 180, 190], [60, 120, 255], [255, 140, 0], [230, 40, 200]);
    let (z, x, y) = (5u8, 7u32, 11u32);
    for (name, idx) in [("obs", tl.now_index.saturating_sub(1)), ("fc1h", tl.now_index + 5), ("fc6h", tl.slots.len() - 1)] {
        let Some(s) = tl.slots.get(idx) else { continue };
        let t = r.tile(s, z, x, y);
        let cov = t.px.iter().filter(|p| **p != NO_DATA).count();
        let wet = t.px.iter().filter(|p| dbz(**p).is_some_and(|d| d >= 15.0)).count();
        let ids: Vec<_> = s.picks.iter().map(|(i, _)| r.sources()[*i].id()).collect();
        println!("{name}: t={} picks={ids:?} covered={cov} wet={wet}", s.time - now);
        image::save_buffer(format!("{out}/radar_{name}.png"), &ramp.paint(&t), 256, 256, image::ExtendedColorType::Rgba8).unwrap();
    }
    // Outside the US: RainViewer fills (IEM/HRRR skip by coverage box).
    let (ex, ey) = tang_radar::tile_of(5, 10.0, 50.0);
    let s = tl.slots[..tl.now_index].iter().rev().find(|s| s.picks.len() > 1).unwrap_or(&tl.slots[0]);
    let t = r.tile(s, 5, ex, ey);
    image::save_buffer(format!("{out}/radar_europe.png"), &ramp.paint(&t), 256, 256, image::ExtendedColorType::Rgba8).unwrap();
    println!("europe obs covered={}", t.px.iter().filter(|p| **p != NO_DATA).count());
    println!("credits: {:?}", r.attribution());
}
