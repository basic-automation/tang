//! The home wordmark's letters for the renderer: Shrikhand rasterised at the
//! device scale and turned into a signed distance field, which the emboss
//! pass raises like a card (ridge, cup, shadow, grain and the wallpaper
//! through it, the same as the Lowdown).

use std::sync::Mutex;

static FONT: &[u8] = include_bytes!("../assets/fonts/Shrikhand-Regular.ttf");

/// Where the letters sit inside the wordmark widget (dp, from its top left).
#[derive(Clone, PartialEq, Debug)]
pub struct Spec {
    pub text: String,
    pub size: f32,
    pub left: f32,
    pub line_top: f32,
    pub line_h: f32,
    pub wrap_w: f32,
    pub lines: usize,
}

/// The spec the home wordmark drew last frame (None: not shown raised).
pub static SPEC: Mutex<Option<Spec>> = Mutex::new(None);

/// Room (dp) round the letters for the shadow and the bend to fade out.
const PAD: f32 = 48.0;
/// The paper ridge round each letter (dp, the design's 4 dp): the raised
/// shape is the letters grown by it, so the cup is the letter itself.
const RIDGE: f32 = 4.0;

/// What the uploaded field was made from: the letters, their box (px), where in a
/// pixel they start (1/64 px) and the scale. Not where the box is: moving or hiding
/// it keeps the field (making one takes tens of ms on a phone).
static LAST: Mutex<Option<(Spec, [usize; 2], [i32; 2], u32)>> = Mutex::new(None);

/// The word's page is `dx` (logical px) off rest.
pub fn shift(dx: f32, s: f32) { gpui_wgpu::emboss::set_word_dx(dx * s) }

/// Show the field for widget rect `r` (dp) at scale `s` (made when it changed), or hide it.
pub fn update(r: Option<[f32; 4]>, s: f32) {
    let spec = SPEC.lock().unwrap().clone();
    let (Some(mut sp), Some(r)) = (spec, r) else { return gpui_wgpu::emboss::place_word(None) };
    // A widget easing to its size moves these by hundredths of a pixel a frame: the
    // letters land on whole pixels anyway, and one word never wraps.
    sp.line_top = (sp.line_top * s * 4.0).round() / (s * 4.0);
    if sp.text.split_whitespace().nth(1).is_none() { sp.wrap_w = 0.0 }
    let pad = (PAD * s).ceil();
    let (x0, y0) = ((r[0] * s - pad).floor(), (r[1] * s - pad).floor());
    let (w, h) = ((r[2] * s + 2.0 * pad).ceil() as usize, (r[3] * s + 2.0 * pad).ceil() as usize);
    let (ox, oy) = (r[0] * s - x0, r[1] * s - y0);
    let key = (sp, [w, h], [ox, oy].map(|v| (v * 64.0).round() as i32), s.to_bits());
    let mut last = LAST.lock().unwrap();
    if last.as_ref() != Some(&key) {
        let mask = raster(&key.0, s, ox, oy, w, h);
        let d: Vec<f32> = sdf(&mask, w, h).into_iter().map(|v| v - RIDGE * s).collect();
        gpui_wgpu::emboss::set_word(Some((x0, y0, w as u32, h as u32, d)));
        *last = Some(key);
    }
    gpui_wgpu::emboss::place_word(Some((x0, y0)));
}

/// Greedy word wrap by Shrikhand advances (as the text layout wraps).
fn wrap(text: &str, em_w: impl Fn(&str) -> f32, line_em: f32, max: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![String::new()];
    for word in text.split_whitespace() {
        let cur = out.last().unwrap();
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if cur.is_empty() || em_w(&cand) <= line_em {
            *out.last_mut().unwrap() = cand;
        } else {
            out.push(word.to_string());
        }
    }
    out.truncate(max.max(1));
    out
}

/// Alpha coverage (0..1) of the letters in a `w`×`h` px box whose widget
/// origin is at (`ox`, `oy`) px.
fn raster(sp: &Spec, s: f32, ox: f32, oy: f32, w: usize, h: usize) -> Vec<f32> {
    use swash::scale::{Render, ScaleContext, Source};
    use swash::zeno::{Format, Vector};
    let mut out = vec![0.0f32; w * h];
    let Some(font) = swash::FontRef::from_index(FONT, 0) else { return out };
    let px = sp.size * s;
    let m = font.metrics(&[]).scale(px);
    let gm = font.glyph_metrics(&[]).scale(px);
    let cmap = font.charmap();
    let em_w = |t: &str| t.chars().map(|c| gm.advance_width(cmap.map(c))).sum::<f32>() / px;
    let lines = wrap(&sp.text, em_w, sp.wrap_w / sp.size, sp.lines);
    let mut ctx = ScaleContext::new();
    let mut scaler = ctx.builder(font).size(px).hint(false).build();
    let line_h = sp.line_h * s;
    for (li, line) in lines.iter().enumerate() {
        // The baseline sits where the text layout centres the font's box in the line.
        let top = oy + sp.line_top * s + li as f32 * line_h;
        let base = top + (line_h - (m.ascent + m.descent)) / 2.0 + m.ascent;
        let mut pen = ox + sp.left * s;
        for ch in line.chars() {
            let gid = cmap.map(ch);
            let fx = pen.fract();
            if let Some(img) = Render::new(&[Source::Outline]).format(Format::Alpha).offset(Vector::new(fx, 0.0)).render(&mut scaler, gid) {
                let pl = img.placement;
                let (gx, gy) = (pen.floor() as i32 + pl.left, base.round() as i32 - pl.top);
                for yy in 0..pl.height as i32 {
                    let ty = gy + yy;
                    if ty < 0 || ty >= h as i32 { continue; }
                    for xx in 0..pl.width as i32 {
                        let tx = gx + xx;
                        if tx < 0 || tx >= w as i32 { continue; }
                        let a = img.data[(yy * pl.width as i32 + xx) as usize] as f32 / 255.0;
                        let o = &mut out[ty as usize * w + tx as usize];
                        *o = o.max(a);
                    }
                }
            }
            pen += gm.advance_width(gid);
        }
    }
    out
}

/// Signed distance (px, negative inside) from alpha coverage: exact Euclidean
/// transforms of the inside and the outside, with the anti-aliased edge
/// giving the sub-pixel offset.
fn sdf(a: &[f32], w: usize, h: usize) -> Vec<f32> {
    const INF: f32 = 1e10;
    let inside: Vec<bool> = a.iter().map(|&v| v >= 0.5).collect();
    let dist = |seed: &dyn Fn(usize) -> bool| -> Vec<f32> {
        let mut f: Vec<f32> = (0..w * h).map(|i| if seed(i) { 0.0 } else { INF }).collect();
        edt2(&mut f, w, h);
        f.iter().map(|v| v.sqrt()).collect()
    };
    let d_out = dist(&|i| inside[i]);
    let d_in = dist(&|i| !inside[i]);
    (0..w * h)
        .map(|i| {
            // Edge pixels: the coverage says how far the true edge is.
            let e = 0.5 - a[i];
            if inside[i] { -(d_in[i] - 0.5) + e.max(-0.5).min(0.0) } else { d_out[i] - 0.5 + e.min(0.5).max(0.0) }
        })
        .collect()
}

/// In-place 2D squared Euclidean distance transform (Felzenszwalb).
fn edt2(f: &mut [f32], w: usize, h: usize) {
    let n = w.max(h);
    let (mut v, mut z, mut d, mut g) = (vec![0usize; n], vec![0.0f32; n + 1], vec![0.0f32; n], vec![0.0f32; n]);
    for x in 0..w {
        for y in 0..h { g[y] = f[y * w + x]; }
        edt1(&g[..h], &mut d[..h], &mut v, &mut z);
        for y in 0..h { f[y * w + x] = d[y]; }
    }
    for y in 0..h {
        g[..w].copy_from_slice(&f[y * w..y * w + w]);
        edt1(&g[..w], &mut d[..w], &mut v, &mut z);
        f[y * w..y * w + w].copy_from_slice(&d[..w]);
    }
}

fn edt1(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    if n == 0 { return; }
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    for q in 1..n {
        let mut s;
        loop {
            let p = v[k];
            s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * q as f32 - 2.0 * p as f32);
            if s <= z[k] && k > 0 { k -= 1; } else { break; }
        }
        if s <= z[k] { // k == 0 and still not past: replace
            v[0] = q; z[0] = f32::NEG_INFINITY; z[1] = f32::INFINITY; k = 0; continue;
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f32 { k += 1; }
        let p = v[k];
        d[q] = (q as f32 - p as f32).powi(2) + f[p];
    }
}
