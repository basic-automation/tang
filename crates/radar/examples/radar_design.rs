//! Base-map PNG for the design file (FigCraft mocks): the app's own layers, bottom
//! up — hillshade, water, roads, borders — over a transparent background.
//! `radar_design OUT.png LAT LON Z INK_HEX WATER_HEX`
use tang_radar::{basemap, http::Http, streets::{Streets, Style}, terrain::Terrain};
fn hex(s: &str) -> [u8; 3] { let h = s.trim_start_matches('#'); [0, 2, 4].map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()) }
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (lat, lon, z): (f64, f64, u8) = (a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].parse().unwrap());
    let (ink, water) = (hex(&a[5]), hex(&a[6]));
    let n = 256.0 * (1u64 << z) as f64;
    let r = lat.to_radians();
    let (ox, oy) = (((lon + 180.0) / 360.0 * n - 384.0).round(), ((1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n - 512.0).round());
    let h = Http::default();
    let mut c = Terrain::new().render(&h, z, ox, oy, 768, 1024, ink, 120).unwrap_or(vec![0; 768 * 1024 * 4]);
    Streets::new().render(&h, z, ox, oy, 768, 1024, &Style { ink, water: Some([water[0], water[1], water[2], 140]) }, &mut c);
    basemap::over(&mut c, &basemap::render(z, ox, oy, 768, 1024, &basemap::Style::themed(ink)));
    image::save_buffer(&a[1], &c, 768, 1024, image::ExtendedColorType::Rgba8).unwrap();
}
