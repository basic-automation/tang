//! Live check: terrain + water + roads for one view, drawn like the app's base map.
use tang_radar::{basemap, http::Http, streets::{Streets, Style}, terrain::Terrain};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let out = a.get(1).cloned().unwrap_or(".".into());
    let (z, lat, lon): (u8, f64, f64) = (a.get(2).map_or(9, |s| s.parse().unwrap()), a.get(3).map_or(30.5, |s| s.parse().unwrap()), a.get(4).map_or(-97.7, |s| s.parse().unwrap()));
    let n = 256.0 * (1u64 << z) as f64;
    let r = lat.to_radians();
    let (ox, oy) = ((lon + 180.0) / 360.0 * n - 384.0, (1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n - 512.0);
    let h = Http::default();
    let ink = [40, 36, 30];
    let t0 = std::time::Instant::now();
    let mut c = Terrain::new().render(&h, z, ox, oy, 768, 1024, ink, 110).unwrap_or(vec![0; 768 * 1024 * 4]);
    println!("terrain {} ms", t0.elapsed().as_millis());
    let any = Streets::new().render(&h, z, ox, oy, 768, 1024, &Style { ink, water: Some([70, 110, 140, 150]) }, &mut c);
    basemap::over(&mut c, &basemap::render(z, ox, oy, 768, 1024, &basemap::Style::themed(ink)));
    println!("roads {any}, {} ms", t0.elapsed().as_millis());
    for p in c.chunks_exact_mut(4) { let a = p[3] as u32; for (i, bg) in [245u32, 241, 228].iter().enumerate() { p[i] = ((p[i] as u32 * a + bg * (255 - a)) / 255) as u8 } p[3] = 255 }
    image::save_buffer(format!("{out}/base_z{z}.png"), &c, 768, 1024, image::ExtendedColorType::Rgba8).unwrap();
}
