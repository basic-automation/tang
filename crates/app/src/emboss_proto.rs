//! Prototype: the wallpaper drawn by the renderer itself, raised under the home
//! icons (`gpui_wgpu::emboss`). On only while `files/emboss` exists; it reads
//! the current system wallpaper once and the icon tiles' rects every frame.

use std::sync::OnceLock;
use tang_core::a11y::Node;

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = tang_android_bridge::actions::files_dir().join("emboss").exists();
        if on { load_wallpaper() }
        on
    })
}

fn load_wallpaper() {
    let dir = tang_android_bridge::actions::files_dir();
    let p = dir.join("emboss-wall");
    // The system wallpaper needs storage access Tang doesn't hold; fall back to
    // the Tang theme's own wallpaper from the APK.
    let bytes = if tang_android_bridge::theme::copy_system_wallpaper(&p.to_string_lossy()) {
        std::fs::read(&p).ok()
    } else {
        log::warn!("emboss: system wallpaper unreadable; using the Tang bundle's");
        {
            // files/emboss may name the APK wallpaper to use (e.g. bundles/craft/1.webp).
            let named = std::fs::read_to_string(dir.join("emboss")).unwrap_or_default();
            let named = named.trim();
            tang_android_bridge::theme::asset_bytes(if named.is_empty() { "bundles/tang/1.webp" } else { named })
        }.map_err(|e| log::error!("emboss: asset: {e}")).ok()
    };
    let Some(bytes) = bytes else { return };
    match tang_android_bridge::theme::decode_argb(&bytes) {
        Ok((w, h, argb)) => {
            let mut rgba = Vec::with_capacity(argb.len() * 4);
            for v in argb {
                let v = v as u32;
                rgba.extend_from_slice(&[(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]);
            }
            log::info!("emboss: wallpaper {w}x{h}");
            gpui_wgpu::emboss::set_wallpaper(Some((w, h, rgba)));
        }
        Err(e) => log::error!("emboss: decode wallpaper: {e}"),
    }
}

/// Raise the app tiles (`under`, `over`: logical px) at window scale `s`.
/// True when the shapes changed (draw once more).
pub fn update(under: &[Node], over: &[Node], s: f32) -> bool {
    use gpui_wgpu::emboss::{set_look, set_shapes, Look, Shape};
    let f = |v: f32| v * s;
    set_look(Look { band: f(30.0), refract: f(14.0), shade: 0.55, shadow: f(8.0) });
    let shapes = under.iter().chain(over).filter_map(|n| {
        let [x, y, w, h] = n.rect;
        ((36.0..=72.0).contains(&w) && (w - h).abs() < 3.0)
            .then(|| Shape { rect: [f(x + 2.0), f(y + 2.0), f(x + w - 2.0), f(y + h - 2.0)], radius: f(15.0), height: f(12.0) })
    }).collect();
    set_shapes(shapes)
}
