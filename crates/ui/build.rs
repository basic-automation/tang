//! Gzips the reading faces into OUT_DIR. The app `.so` is stored uncompressed
//! in the APK (extractNativeLibs=false), so raw TTFs would cost their full size.
use std::io::Write;

const FONTS: &[&str] = &[
    "Literata-Regular.ttf",
    "Literata-Bold.ttf",
    "Inter-Regular.ttf",
    "Inter-Bold.ttf",
    "AtkinsonHyperlegibleNext-Regular.ttf",
    "AtkinsonHyperlegibleNext-Bold.ttf",
    "OpenDyslexic-Regular.otf",
    "OpenDyslexic-Bold.otf",
];

fn main() {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    for f in FONTS {
        let src = format!("assets/fonts/{f}");
        println!("cargo:rerun-if-changed={src}");
        let data = std::fs::read(&src).unwrap_or_else(|e| panic!("{src}: {e}"));
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(&data).unwrap();
        std::fs::write(out.join(format!("{f}.gz")), enc.finish().unwrap()).unwrap();
    }
}
