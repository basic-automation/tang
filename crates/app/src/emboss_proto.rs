//! Prototype: the wallpaper drawn by the renderer itself, raised under the home
//! icons (`gpui_wgpu::emboss`). On only while `files/emboss` exists; it reads
//! the current system wallpaper once and the icon tiles' rects every frame.

use std::sync::OnceLock;
use tang_core::a11y::Node;

pub fn on() -> bool {
    static FIRST: std::sync::Once = std::sync::Once::new();
    let on = on_flag();
    if on && !paper() { FIRST.call_once(reload) }
    on
}

fn on_flag() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = tang_android_bridge::actions::files_dir().join("emboss").exists();
        on
    })
}

/// `files/emboss` says `paper`: a procedural paper sheet in the theme's colour.
fn paper() -> bool {
    std::fs::read_to_string(tang_android_bridge::actions::files_dir().join("emboss")).is_ok_and(|t| t.trim().starts_with("paper"))
}

/// `paper #RRGGBB`: the sheet in that exact colour instead of the theme's.
fn paper_colour() -> Option<[f32; 3]> {
    let t = std::fs::read_to_string(tang_android_bridge::actions::files_dir().join("emboss")).ok()?;
    let h = t.trim().strip_prefix("paper")?.trim().strip_prefix('#')?;
    let v = u32::from_str_radix(h.get(..6)?, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8].map(|c| c as f32 / 255.0))
}

/// `files/emboss` says `grain`: the paper grain as a film over the wallpaper.
fn grain() -> bool {
    std::fs::read_to_string(tang_android_bridge::actions::files_dir().join("emboss")).is_ok_and(|t| t.trim() == "grain")
}

/// OKLab lightness of `rgb` (0..1 sRGB).
fn oklab_l(rgb: [f32; 3]) -> f32 {
    let [r, g, b] = rgb.map(srgb_to_lin);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s
}

/// Lightness step of the paper specks (OKLab L), as in the design mock.
const GRAIN: f32 = 0.010;
/// Over a photo the specks compete with its own detail: a stronger step.
const GRAIN_PHOTO: f32 = 0.025;

fn srgb_to_lin(c: f32) -> f32 { if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }
fn lin_to_srgb(c: f32) -> f32 { if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } }

/// `rgb` (0..1 sRGB) moved by `dl` in OKLab lightness.
fn shift_l(rgb: [f32; 3], dl: f32) -> [f32; 3] {
    let [r, g, b] = rgb.map(srgb_to_lin);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let ll = (0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s + dl).clamp(0.0, 1.0);
    let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let bb = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    let l = (ll + 0.3963377774 * a + 0.2158037573 * bb).powi(3);
    let m = (ll - 0.1055613458 * a - 0.0638541728 * bb).powi(3);
    let s = (ll - 0.0894841775 * a - 1.2914855480 * bb).powi(3);
    [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
     -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
     -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s].map(|c| lin_to_srgb(c.max(0.0)).clamp(0.0, 1.0))
}

/// Tang's own copy of the home wallpaper it last set (`home-wall.png`), with
/// the system's id for it (`home-wall.id`): no permission needed.
pub fn own_copy() -> (std::path::PathBuf, std::path::PathBuf) {
    let d = tang_android_bridge::actions::files_dir();
    (d.join("home-wall.png"), d.join("home-wall.id"))
}

/// Load the wallpaper the sheet bends, off the UI thread: Tang's own copy if
/// it's still the one showing; else the system wallpaper (needs "All files
/// access" on Android 13+, asked for once); else none (grain film only).
pub fn reload() {
    if !on_flag() || paper() { return }
    std::thread::spawn(|| {
        let (png, idf) = own_copy();
        let cur = tang_android_bridge::theme::wallpaper_id(1);
        // Only when the wallpaper actually changed (this runs on each id check).
        static LAST: std::sync::Mutex<Option<Option<i32>>> = std::sync::Mutex::new(None);
        if LAST.lock().map(|mut l| { let same = *l == Some(cur) && cur.is_some(); *l = Some(cur); same }).unwrap_or(false) { return }
        let mine = std::fs::read_to_string(&idf).ok().and_then(|t| t.trim().parse::<i32>().ok());
        let dir = tang_android_bridge::actions::files_dir();
        let tmp = dir.join("emboss-wall");
        let bytes = if cur.is_some() && cur == mine {
            log::info!("emboss: wallpaper from Tang's own copy");
            std::fs::read(&png).ok()
        } else if tang_android_bridge::theme::copy_system_wallpaper(&tmp.to_string_lossy()) {
            log::info!("emboss: wallpaper read from the system");
            std::fs::read(&tmp).ok()
        } else {
            log::warn!("emboss: system wallpaper unreadable (no All files access); grain only");
            let asked = dir.join("emboss-asked");
            if !asked.exists() {
                let _ = std::fs::write(&asked, "");
                tang_android_bridge::theme::request_all_files_access();
            }
            None
        };
        let Some(bytes) = bytes else { gpui_wgpu::emboss::set_wallpaper(None); return };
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
    });
}

/// Raise the app tiles (`under`, `over`: logical px) at window scale `s`.
/// True when the shapes changed (draw once more).
/// Where the room light's reflection sits on the screen (device px). The light
/// stays put in the room, so tilting the phone slides it the other way. The
/// resting grip drifts in slowly (~3 s), so any holding angle rests at the
/// default spot, upper left.
fn light_at(vw: f32, vh: f32) -> [f32; 2] {
    static REST: std::sync::Mutex<Option<[f32; 3]>> = std::sync::Mutex::new(None);
    let g = *tang_android_bridge::events::TILT.lock().unwrap();
    let mut rest = REST.lock().unwrap();
    let r = rest.get_or_insert(g);
    for i in 0..3 { r[i] += (g[i] - r[i]) * 0.01; }
    let (dx, dy) = (g[0] - r[0], g[1] - r[1]);
    let k = 1.6;
    [vw * (0.32 + dx * k), vh * (0.22 - dy * k)]
}

pub fn update(under: &[Node], over: &[Node], s: f32, bg: tang_theme::Rgb, vw: f32, vh: f32) -> bool {
    use gpui_wgpu::emboss::{set_look, set_shapes, Look, Shape};
    let f = |v: f32| v * s;
    let base = paper_colour().unwrap_or([bg.r(), bg.g(), bg.b()].map(|c| c as f32 / 255.0));
    let (dk, lt) = (shift_l(base, -GRAIN), shift_l(base, GRAIN));
    set_look(Look {
        band: f(30.0), refract: f(14.0), shade: 0.55, shadow: f(8.0),
        paper: (paper() || grain()).then_some(base),
        // The mock's noise layers: fine dark specks at density 0.5, coarser light ones at 0.3.
        dark: [dk[0], dk[1], dk[2], 0.5], light: [lt[0], lt[1], lt[2], 0.3],
        fine: 1.0, coarse: 2.0, // device px: as tight as the screen allows
        // Over a wallpaper the specks are black / white; their opacity gives the
        // same lightness step over the theme's surface (dark: GRAIN/L of the
        // way to black, light: GRAIN/(1-L) of the way to white).
        grain_over: grain(),
        glint: light_at(vw, vh),
        sheen: 0.15,
        sheen_r: vw.max(vh) * 0.45,
        alphas: { let l = oklab_l(base).clamp(0.05, 0.95); [(GRAIN_PHOTO / l).min(0.3), (GRAIN_PHOTO / (1.0 - l)).min(0.3)] },
    });
    let shapes = under.iter().chain(over).filter_map(|n| {
        let [x, y, w, h] = n.rect;
        ((36.0..=72.0).contains(&w) && (w - h).abs() < 3.0)
            .then(|| Shape { rect: [f(x + 2.0), f(y + 2.0), f(x + w - 2.0), f(y + h - 2.0)], radius: f(15.0), height: f(12.0) })
    }).collect();
    set_shapes(shapes)
}
