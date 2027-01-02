//! Prototype: the wallpaper drawn by the renderer itself, raised under the home
//! icons (`gpui_wgpu::emboss`). On only while `files/emboss` exists; it reads
//! the current system wallpaper once and the icon tiles' rects every frame.

use std::sync::OnceLock;
use tang_core::a11y::Node;

pub fn on() -> bool {
    static FIRST: std::sync::Once = std::sync::Once::new();
    let on = on_flag();
    // Paper too: the wallpaper peeks through the sheet.
    if on { FIRST.call_once(reload) }
    on
}

fn on_flag() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = tang_android_bridge::actions::files_dir().join("emboss").exists();
        on
    })
}

/// What `files/emboss` says (None: no file), read once and again after
/// [`set_background`]: this is asked several times a frame.
static FLAG: std::sync::RwLock<Option<Option<std::sync::Arc<str>>>> = std::sync::RwLock::new(None);
fn flag() -> Option<std::sync::Arc<str>> {
    if let Some(v) = &*FLAG.read().unwrap() { return v.clone() }
    let v: Option<std::sync::Arc<str>> = std::fs::read_to_string(tang_android_bridge::actions::files_dir().join("emboss")).ok().map(|t| t.trim().into());
    *FLAG.write().unwrap() = Some(v.clone());
    v
}

/// `files/emboss` says `paper`: a procedural paper sheet in the theme's colour.
/// The home background choices: (label, flag file contents).
/// The paper always takes the theme's background in its light or dark mode
/// (no fixed Tang Light / Tang Dark sheets).
pub const BACKGROUNDS: [(&str, &str); 2] = [
    ("Photo", "grain"),
    ("Theme colour", "paper"),
];

/// Which of [`BACKGROUNDS`] is on (None: the paper look is off).
pub fn background() -> Option<usize> {
    let t = flag();
    let t = t.as_deref()?;
    Some(BACKGROUNDS.iter().position(|(_, f)| f.eq_ignore_ascii_case(t)).unwrap_or(if t.starts_with("paper") { 1 } else { 0 }))
}

/// Switch the background to [`BACKGROUNDS`]`[i]` and reload the photo.
pub fn set_background(i: usize) {
    let path = tang_android_bridge::actions::files_dir().join("emboss");
    if let Err(e) = std::fs::write(&path, BACKGROUNDS[i % BACKGROUNDS.len()].1) {
        log::warn!("background: {e}");
    }
    *FLAG.write().unwrap() = None;
    reload();
}

pub fn paper() -> bool {
    flag().is_some_and(|t| t.starts_with("paper"))
}


/// `files/emboss` says `grain`: the paper grain as a film over the wallpaper.
fn grain() -> bool {
    flag().is_some_and(|t| &*t == "grain")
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
const GRAIN_PHOTO: f32 = 0.017;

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
    // (Paper too: the wallpaper peeks through the sheet where the light catches it.)
    if !on_flag() { return }
    // One load at a time (startup and resume can ask together).
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if BUSY.swap(true, std::sync::atomic::Ordering::AcqRel) { return }
    std::thread::spawn(|| {
        struct Done;
        impl Drop for Done { fn drop(&mut self) { BUSY.store(false, std::sync::atomic::Ordering::Release) } }
        let _done = Done;
        let (png, idf) = own_copy();
        let cur = tang_android_bridge::theme::wallpaper_id(1);
        // Only when the wallpaper actually changed (this runs on each id check).
        // Remembered only once it's actually loaded: a failed read (no "All
        // files access" yet, e.g. right after a reinstall resets the grant)
        // is retried on the next check instead of sticking at grain only.
        static LAST: std::sync::Mutex<Option<Option<i32>>> = std::sync::Mutex::new(None);
        if LAST.lock().map(|l| *l == Some(cur) && cur.is_some()).unwrap_or(false) { return }
        let remember = move || { if let Ok(mut l) = LAST.lock() { *l = Some(cur) } };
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
                remember();
            }
            Err(e) => log::error!("emboss: decode wallpaper: {e}"),
        }
    });
}

/// Corner radius of a `size` icon in the current icon shape (mean of its
/// four corners), so the raised key follows the icon's outline.
/// Each corner's effective radius for a `size` icon (TL, TR, BR, BL).
fn key_corner_radii(size: f32) -> [f32; 4] {
    let c = tang_ui::icon_shape().corners(size);
    let eff = |c: &tang_theme::corner_shape::Corner| {
        if !c.k.is_finite() { 0.0 } else if c.k <= 0.0 { c.radius * 0.5 } else { c.radius / c.k.max(1.0) }
    };
    [eff(&c[0]), eff(&c[1]), eff(&c[2]), eff(&c[3])].map(|r| r.clamp(0.0, size * 0.5))
}

/// (radius, corner shares) for a shape whose corners are the icon's at
/// `size`, each grown by `pad` (a key's margin, the dock's inset).
fn key_corners(size: f32, pad: f32, cap: f32) -> (f32, [f32; 4]) {
    let r = key_corner_radii(size).map(|r| (r + pad).min(cap));
    let m = r.iter().cloned().fold(0.0f32, f32::max).max(1e-3);
    (m, r.map(|v| v / m))
}

fn key_radius(size: f32) -> f32 {
    let c = tang_ui::icon_shape().corners(size);
    // A rounded rect stands in for each corner shape: a squircle's corner
    // reads like a round one of radius/k, a bevel or scoop like ~half its
    // radius, a square or notch like none.
    let eff = |c: &tang_theme::corner_shape::Corner| {
        if !c.k.is_finite() { 0.0 } else if c.k <= 0.0 { c.radius * 0.5 } else { c.radius / c.k.max(1.0) }
    };
    (c.iter().map(eff).sum::<f32>() / 4.0).clamp(0.0, size * 0.5)
}

/// How far (0..1) a point lies under a palette arc band (see the shader's
/// lobes: centre, radius, half thickness, mid angle, half span), with an
/// icon's margin so an icon whose centre is near the edge fades too.
pub fn palette_cover(lobes: &[[f32; 6]], x: f32, y: f32) -> f32 {
    let mut best = 0.0f32;
    for l in lobes {
        let (dx, dy) = (x - l[0], y - l[1]);
        let r = (dx * dx + dy * dy).sqrt();
        let th = dx.atan2(dy);
        let d = (th - l[4] + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let along = (d.abs() - l[5]).max(0.0) * l[2];
        let across = ((r - l[2]).abs() - l[3]).max(0.0);
        let out = (along * along + across * across).sqrt();
        let k = (l[3] / (l[2] * 0.62).max(1.0)).clamp(0.0, 1.0);
        // Fully gone within an icon's width of the band, fading over the next 24 dp.
        let m = l[3] / 0.62;
        best = best.max((1.0 - ((out - m) / 24.0)).clamp(0.0, 1.0) * k.max(if l[3] > 1.0 { 1.0 } else { 0.0 }));
    }
    best
}

/// Raise the app tiles (`under`, `over`: logical px) at window scale `s`.
/// True when the shapes changed (draw once more).
/// Up, towards the room's light, in screen axes (x right, y up, z out of the
/// glass): straight from the gravity sensor, so the sheen follows the phone's
/// real angle.
/// Screen offset (dp) of a shadow `len` long cast by the room light, the
/// same direction and reach as the shader's raised shadows.
pub fn shadow_offset(len: f32) -> (f32, f32) {
    let [x, y, z] = light_up();
    let n = (x * x + y * y + z * z).sqrt().max(1e-5);
    let (x, y) = (x / n, y / n);
    let l = (x * x + y * y).sqrt();
    if l < 0.02 { return (len * 0.25, len * 0.7) }
    let reach = (l / 0.7).clamp(0.4, 1.6);
    (-x / l * len * reach, y / l * len * reach)
}

/// The light as drawn: the sensor speaks ~50 times a second, unevenly against the
/// screen's frames, so each frame glides toward its latest word instead of jumping.
static GLIDE: std::sync::Mutex<Option<(std::time::Instant, [f32; 3])>> = std::sync::Mutex::new(None);

/// One frame's step of the glide; true while the light still has some way to go.
pub fn glide() -> bool {
    let to = *tang_android_bridge::events::TILT.lock().unwrap();
    let now = std::time::Instant::now();
    let mut g = GLIDE.lock().unwrap();
    let Some((at, v)) = g.as_mut() else { *g = Some((now, to)); return false };
    // After a rest the first frame is an ordinary frame's step.
    let dt = now.duration_since(*at).as_secs_f32();
    let dt = if dt > 0.05 { 0.008 } else { dt };
    *at = now;
    let (next, moving) = ease(*v, to, dt);
    *v = next;
    moving
}

fn ease(v: [f32; 3], to: [f32; 3], dt: f32) -> ([f32; 3], bool) {
    if (0..3).all(|i| (to[i] - v[i]).abs() < 0.001) { return (to, false) }
    let k = 1.0 - (-dt / 0.04).exp();
    ([0, 1, 2].map(|i| v[i] + (to[i] - v[i]) * k), true)
}

fn light_up() -> [f32; 3] {
    let [x, y, z] = GLIDE.lock().unwrap().map_or_else(|| *tang_android_bridge::events::TILT.lock().unwrap(), |g| g.1);
    // Roll is already eased (all the way round) on the Java side. Near flat
    // the angle swings on tiny moves: fade the turn out there.
    let m = (x * x + y * y).sqrt();
    let ang = x.atan2(y);
    let t = ((m - 0.1) / 0.3).clamp(0.0, 1.0);
    let a = ang * t * t * (3.0 - 2.0 * t);
    [m * a.sin(), m * a.cos(), z]
}

/// Added to a paper card's radius: that card stands twice as high (see `update`).
pub const TALL: f32 = 1.0e4;
/// Added to a radius instead: a small piece raised out of a card's top.
pub const BEAD: f32 = 2.0e4;
/// Something raised out of (or pressed into) the paper, in dp: x, y, w, h, radius
/// (see `update`), then the top and bottom lines it slides under (a scrolling
/// list's edges: the sheet settles flat just before them) and how much
/// narrower than usual its slope is (a pill in a tight well).
pub type PaperCard = [f32; 8];
/// A card nothing cuts off, with the usual slope.
pub fn card([x, y, w, h, r]: [f32; 5]) -> PaperCard { [x, y, w, h, r, f32::MIN, f32::MAX, 1.0] }

/// `files/emboss-debug`, read once: flat colours per region, else the glass's tint.
fn debug_tint() -> f32 {
    static T: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *T.get_or_init(|| match std::fs::read_to_string(tang_android_bridge::actions::files_dir().join("emboss-debug")) { Ok(s) if s.contains("glow") => -2.0, Ok(_) => -1.0, Err(_) => 0.35 })
}

pub fn update(under: &[Node], over: &[Node], glass: &[[f32; 6]], dock: Option<[f32; 4]>, lobes: &[[f32; 6]], label: Option<[f32; 4]>, cards: &[PaperCard], lit: Option<[f32; 4]>, s: f32, bg: tang_theme::Rgb, ink: tang_theme::Rgb, _vw: f32, _vh: f32) -> bool {
    use gpui_wgpu::emboss::{set_look, set_shapes, Finish, Look, Shape};
    let f = |v: f32| v * s;
    let base = [bg.r(), bg.g(), bg.b()].map(|c| c as f32 / 255.0);
    let (dk, lt) = (shift_l(base, -GRAIN), shift_l(base, GRAIN));
    // Solid paper: text on home reads against the paper, not the hidden photo.
    if paper() {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        tang_ui::set_wall_sample(Some(tang_theme::Rgb((q(base[0]) << 16) | (q(base[1]) << 8) | q(base[2]))));
    }
    // The theme's own background (its light or dark mode): the photo wash.
    let tang_bg = [bg.r(), bg.g(), bg.b()].map(|c| c as f32 / 255.0);
    let _ = ink;
    set_look(Look {
        // Paper lifted, not a hard object: little bending (the grain stays the
        // paper's), soft shading.
        band: f(30.0), refract: f(80.0), shade: 0.0, shadow: f(8.0),
        paper: (paper() || grain()).then_some(base),
        // The mock's noise layers: fine dark specks at density 0.5, coarser light ones at 0.3.
        dark: [dk[0], dk[1], dk[2], 0.5], light: [lt[0], lt[1], lt[2], 0.3],
        fine: 1.0, coarse: 2.0, // device px
        // Over a wallpaper the specks are black / white; their opacity gives the
        // same lightness step over the theme's surface (dark: GRAIN/L of the
        // way to black, light: GRAIN/(1-L) of the way to white).
        grain_over: grain(),
        up: light_up(),
        sheen: 0.22,
        // Glass is tinted with the theme's background colour.
        tint: [bg.r() as f32 / 255.0, bg.g() as f32 / 255.0, bg.b() as f32 / 255.0, debug_tint()],
        // Specks are black / white at the opacity that makes the lightness step.
        alphas: { let l = oklab_l(base).clamp(0.05, 0.95); let k = if paper() { GRAIN } else { GRAIN_PHOTO }; [(k / l).min(0.3), (k / (1.0 - l)).min(0.3)] },
        // Photo wallpapers wear a wash of the theme's background, so every background reads as printed on Tang's paper.
        wash: [tang_bg[0], tang_bg[1], tang_bg[2], 0.45],
    });
    tang_ui::PAPER_LOOK.store(true, std::sync::atomic::Ordering::Relaxed);
    // Dock icons' boxes (tiles: the sticker less its shadow room; folders: faces).
    let mut ib: Option<[f32; 4]> = None;
    if let Some([dx, dy, dw, dh]) = dock {
        for n in under.iter().chain(over) {
            let [x, y, w, h] = n.rect;
            let (cx, cy) = (x + w * 0.5, y + h * 0.5);
            if !(cx > dx && cx < dx + dw && cy > dy && cy < dy + dh) { continue; }
            let r = if n.key.starts_with("dock-face/") { [x, y, x + w, y + h] }
                else if n.key.starts_with("tile/") && (36.0..=76.0).contains(&w) { let sh = tang_ui::icon::motion::SHADOW; [x, y, x + w - sh, y + h - sh] }
                else { continue };
            ib = Some(ib.map_or(r, |b| [b[0].min(r[0]), b[1].min(r[1]), b[2].max(r[2]), b[3].max(r[3])]));
        }
    }
    // One shape per tile: a just-moved icon can leave a second, larger anchor
    // (its landing) for the same app; keep the smallest.
    let mut best: std::collections::HashMap<&str, f32> = std::collections::HashMap::new();
    for n in under.iter().chain(over).filter(|n| n.key.starts_with("tile/")) {
        let w = n.rect[2];
        best.entry(n.key.as_str()).and_modify(|b| *b = b.min(w)).or_insert(w);
    }
    let shapes = under.iter().chain(over).filter(|n| !n.key.starts_with("tile/") || best.get(n.key.as_str()).is_some_and(|&b| n.rect[2] <= b + 0.5))
        // Under an open folder's glass the home keys go (the icons fade there too).
        .filter(|n| gpui_wgpu::emboss::float_ok() || n.key == "cmd" || palette_cover(lobes, n.rect[0] + n.rect[2] * 0.5, n.rect[1] + n.rect[3] * 0.5) < 0.5)
        .filter_map(|n| {
        // Dock folders: floating glass panels above the dock.
        if n.key.starts_with("dock-face/") {
            let [x, y, w, h] = n.rect;
            return Some(Shape { rect: [f(x), f(y), f(x + w), f(y + h)], radius: f(key_corners(w, 0.0, w * 0.5).0), height: 0.0, finish: Finish::Panel, corners: key_corners(w, 0.0, w * 0.5).1, clip: Shape::OPEN, squeeze: 1.0 });
        }
        // A folder face drawn under an app icon is a hidden preview (the
        // folder-forming drop target), not a folder on the grid.
        if n.key.starts_with("folder-face/") {
            let [x, y, w, h] = n.rect;
            if under.iter().chain(over).any(|t| t.key.starts_with("tile/") && { let (cx, cy) = (t.rect[0] + t.rect[2] * 0.5, t.rect[1] + t.rect[3] * 0.5); cx > x && cx < x + w && cy > y && cy < y + h }) { return None; }
        }
        let [x, y, w, h] = n.rect;
        let face = n.key.starts_with("folder-face/");
        // Dock icons sit on the glass, not raised.
        if let Some([dx, dy, dw, dh]) = dock { let (cx, cy) = (x + w * 0.5, y + h * 0.5); if cx > dx && cx < dx + dw && cy > dy && cy < dy + dh { return None; } }
        if n.key.starts_with("folder/") { return None; }
        if (16.0..=160.0).contains(&w) && (w - h).abs() < 3.0 {
            // The key is padded past the icon, so its ridge stands clear of the
            // icon and the cup shows as a ring between them.
            let pad_ = tang_core::layout::KEY_PAD.min(w * 0.2); #[allow(non_snake_case)] let PAD = pad_;
            // The node is the sticker box, which keeps room for the icon's
            // hard shadow at its bottom-right; the icon is the rest.
            let sh = if face { 0.0 } else { tang_ui::icon::motion::SHADOW };
            let (w, h) = (w - sh, h - sh);
            Some(Shape { rect: [f(x - PAD), f(y - PAD), f(x + w + PAD), f(y + h + PAD)], radius: f(key_corners(w, PAD, w * 0.5 + PAD).0), height: 0.0, finish: Finish::Gloss, corners: key_corners(w, PAD, w * 0.5 + PAD).1, clip: Shape::OPEN, squeeze: 1.0 })
        } else if n.text.starts_with("Command bar") && w > 200.0 && (40.0..=140.0).contains(&h) {
            // The command bar: glass, not raised.
            // The node keeps the pill's reserved margins (ring, lift, shadow): the body is inside them.
            use tang_ui::pill::{RESERVED_ABOVE as RA, RESERVED_BELOW as RB, RESERVED_LEFT as RL, RESERVED_RIGHT as RR};
            let (x0, y0, x1, y1) = (x + RL, y + RA, x + w - RR, y + h - RB);
            Some(Shape { rect: [f(x0), f(y0), f(x1), f(y1)], radius: f((y1 - y0) * 0.5), height: 0.0, finish: Finish::Glass, corners: [1.0; 4], clip: Shape::OPEN, squeeze: 1.0 })
        } else { None }
    }).collect::<Vec<_>>();
    // The liquid-glass dock: a pill inset like the mock (12 dp sides), radius
    // half its height up to 39 dp.
    let mut shapes = shapes;
    if let Some([x, y, w, h]) = dock {
        // Sides: 12 dp in from the screen. Height: the
        // icons, centred, with 12 dp above and below.
        // The same 12 dp margin round the icons on all four sides.
        let (x0, x1) = ib.map_or((x + 12.0, x + w - 12.0), |b| ((b[0] - 12.0).max(x + 4.0), (b[2] + 12.0).min(x + w - 4.0)));
        let (y0, y1) = ib.map_or((y + 4.0, y + h - 2.0), |b| (b[1] - 12.0, b[3] + 12.0));
        shapes.push(Shape { rect: [f(x0), f(y0), f(x1), f(y1)], radius: f(key_corners((y1 - y0) - 24.0, 12.0, (y1 - y0) * 0.5).0), height: 0.0, finish: Finish::Dock, corners: key_corners((y1 - y0) - 24.0, 12.0, (y1 - y0) * 0.5).1, clip: Shape::OPEN, squeeze: 1.0 });
    }
    // An open folder's glass palette: one lobe per icon (centre x, y, radius).
    // Each is an arc band: rect = (centre x, y, radius, half thickness), radius
    // field = mid angle (0 up, clockwise), height = half span (radians).
    // The folder's name chip: a glass pill merged into the palette.
    if let Some([x, y, w, h]) = label {
        shapes.push(Shape { rect: [f(x), f(y), f(x + w), f(y + h)], radius: f(h * 0.5), height: 0.0, finish: if gpui_wgpu::emboss::float_ok() { Finish::Float } else { Finish::Dock }, corners: [1.0; 4], clip: Shape::OPEN, squeeze: 1.0 });
    }
    for &[x, y, r, th, mid, half] in lobes {
        shapes.push(Shape { rect: [f(x), f(y), f(r), f(th)], radius: mid, height: half, finish: Finish::Lobe, corners: [1.0; 4], clip: Shape::OPEN, squeeze: 1.0 });
    }
    #[allow(non_snake_case)] let SCALE_FOR_LOG = f(1.0);
    // With emboss-debug on, log the shapes when they change (finding a stray glass plate).
    if debug_tint() < 0.0 {
        static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
        let g = format!("dock={dock:?} lobes={lobes:?} shapes={:?}", shapes.iter().map(|s| (s.finish, s.rect.map(|v| (v / SCALE_FOR_LOG).round()))).collect::<Vec<_>>());
        if let Ok(mut l) = LAST.lock() { if *l != g { log::info!("emboss: {g}"); *l = g; } }
    }
    // The lowdown: a raised paper card (the design), flat on top.
    // Paper cards (the lowdown, feed stories, round keys): x, y, w, h, radius.
    for &[x, y, w, h, r, top, bottom, squeeze] in cards {
        // r < 0: a well pressed into the paper (the command bar's latex).
        // r ≥ TALL: a card raised twice as high (the feed's + button), radius r − TALL.
        // r ≥ BEAD: a piece raised out of a card.
        if r >= BEAD {
            shapes.push(Shape { rect: [f(x), f(y), f(x + w), f(y + h)], radius: f((r - BEAD).min(h * 0.5).min(w * 0.5)), height: 0.0, finish: Finish::Lit, corners: [1.0; 4], clip: Shape::OPEN, squeeze });
            continue;
        }
        let (r, tall) = if r >= TALL { (r - TALL, 2.0) } else { (r, 0.0) };
        let (fin, r) = if r < 0.0 { (Finish::Glass, -r) } else { (Finish::Card, r) };
        shapes.push(Shape { rect: [f(x), f(y), f(x + w), f(y + h)], radius: f(r.min(h * 0.5).min(w * 0.5)), height: tall, finish: fin, corners: [1.0; 4], clip: [if top > -1e6 { f(top) } else { -1e9 }, if bottom < 1e6 { f(bottom) } else { 1e9 }], squeeze });
    }
    // The app drawer's glass (recent apps, A–Z rail, scrub bubble): the dock's liquid glass.
    // A negative radius: floating glass over the UI (the scrub bubble), which
    // bends the icons and bumps under it.
    // A shape size > 0: the corners follow the icon shape (scaled to that
    // size) plus r of padding, like the dock.
    for &[x, y, w, h, r, shape] in glass {
        // shape < 0: a well pressed into floating glass (an inset track).
        if shape < 0.0 {
            if gpui_wgpu::emboss::float_ok() {
                shapes.push(Shape { rect: [f(x), f(y), f(x + w), f(y + h)], radius: f(r.abs().min(h * 0.5)), height: if shape < -1.5 { -2.0 } else { -1.0 }, finish: Finish::Float, corners: [1.0; 4], clip: Shape::OPEN, squeeze: 1.0 });
            }
            continue;
        }
        let fin = if r < 0.0 && gpui_wgpu::emboss::float_ok() { Finish::Float } else { Finish::Dock };
        let (rad, corners) = if shape > 0.0 { key_corners(shape, r, w.min(h) * 0.5) } else { (r.abs().min(h * 0.5), [1.0; 4]) };
        shapes.push(Shape { rect: [f(x), f(y), f(x + w), f(y + h)], radius: f(rad), height: 0.0, finish: fin, corners, clip: Shape::OPEN, squeeze: 1.0 });
    }
    if let Some([x, y, w, h]) = lit {
        shapes.push(Shape { rect: [f(x), f(y), f(x + w), f(y + h)], radius: 0.0, height: 0.0, finish: Finish::Lit, corners: [1.0; 4], clip: Shape::OPEN, squeeze: 1.0 });
    }
    set_shapes(shapes)
}

#[cfg(test)]
mod tests {
    #[test]
    fn light_glides_and_arrives() {
        let (mut v, to, mut n) = ([0.0, 0.7, 0.7], [0.3, 0.6, 0.74], 0);
        loop {
            let (next, moving) = super::ease(v, to, 1.0 / 120.0);
            assert!(next[0] >= v[0] && next[0] <= to[0] + 1e-6);
            v = next;
            if !moving { break }
            n += 1;
            assert!(n < 60);
        }
        assert_eq!(v, to);
    }
}
