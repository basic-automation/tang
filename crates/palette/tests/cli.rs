#![cfg(feature = "desktop")]
use std::process::Command;

use launcher_theme::{contrast_ratio, Mode, Theme};

#[test]
fn cli_on_generated_image_and_hex() {
    let dir = std::env::temp_dir().join(format!("tang-palette-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("wall.png");
    let img = image::RgbImage::from_fn(200, 120, |x, y| {
        if (x / 20 + y / 20) % 5 == 0 { image::Rgb([230, 120, 30]) } else { image::Rgb([30, 70, 160]) }
    });
    img.save(&path).unwrap();

    let bin = env!("CARGO_BIN_EXE_tang-palette");
    for (arg, mode, flag) in [(path.to_str().unwrap(), Mode::Dark, "--dark"), ("#e06c75", Mode::Light, "--light")] {
        let out = Command::new(bin).args([arg, flag]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("oklch("));
        let t = Theme::parse("wallpaper", &text).unwrap();
        assert_eq!(t.palette.mode, mode);
        assert!(contrast_ratio(t.text(), t.bg()) >= 4.5);
        assert!(contrast_ratio(t.accent(), t.bg()) >= 3.0);
        if mode == Mode::Dark {
            // Image is mostly blue: accent should be bluish.
            let h = t.palette.accent.h;
            assert!((200.0..300.0).contains(&h), "accent hue {h}");
        }
    }
    let bad = Command::new(bin).arg(dir.join("missing.png")).output().unwrap();
    assert!(!bad.status.success());
    std::fs::remove_dir_all(&dir).ok();
}
