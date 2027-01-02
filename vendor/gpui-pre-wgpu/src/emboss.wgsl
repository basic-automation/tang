// Tang prototype: wallpaper raised into soft bumps under shapes (see emboss.rs).
struct U {
    viewport: vec2<f32>,
    tex: vec2<f32>,
    count: u32,
    band: f32,
    refract: f32,
    shade: f32,
    shadow: f32,
    // Grain-over opacities of the dark and light specks; has_wall: 1 = an image is bound.
    a_dark: f32, a_light: f32, has_wall: f32,
    // rgb: paper colour; a: 1 = solid paper instead of the wallpaper image,
    // 2 = grain film over the wallpaper (or over what's behind the window).
    paper: vec4<f32>,
    // Specks: rgb colour, a = share of cells they cover.
    dark: vec4<f32>,
    light: vec4<f32>,
    // x: fine cell px (dark specks), y: coarse cell px (light specks).
    cells: vec4<f32>,
    // Up to the room's strip light in screen axes: xyw = (x, y, z); z: strength.
    sheen: vec4<f32>,
    tint: vec4<f32>,
    // A wash of the theme's background over a photo wallpaper: rgb, a = amount.
    wash: vec4<f32>,
    // x: no shapes below this y (px); y: top of the app drawer's sheet (less wallpaper below it).
    clip: vec4<f32>,
    // The wordmark's distance field: x, y, w, h in device px (w = 0: none).
    word: vec4<f32>,
    // A card raised twice as high (the feed's + button): l, t, r, b; tall_r.x radius, .y 1 = on.
    // It stands on its own (no fusing) with twice the bevel and shadow.
    tall: vec4<f32>,
    tall_r: vec4<f32>,
    // Reliefs under the sheet (the radar map's terrain): two rects x, y, w, h;
    // topo_k: left and right clip, then how strongly each shows.
    topo_a: vec4<f32>,
    topo_b: vec4<f32>,
    topo_k: vec4<f32>,
    // The same for every pixel, so worked out once a frame (emboss.rs, `light`):
    // toward the light on screen (xy), its reach (z), a field tile's size (w, px); the strip light's axis and
    // its direction square to that axis.
    lit: vec4<f32>,
    strip_a: vec4<f32>,
    strip_l: vec4<f32>,
    // The shapes come sorted by kind; where each run ends: keys and cards, all that
    // the fields hold, wells, raised pills (the floating glass runs to `count`).
    runs: vec4<u32>,
    // Pages swiping past: how high each side's items still stand (0 .. 1): x: the seam
    // between the pages (px), y: left of it, z: right of it, w: no page's wells below this y.
    swell: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> shapes: array<vec4<f32>>;
@group(0) @binding(2) var wall: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;
// Distance fields, recomputed only when the shapes change (fs_field):
// fa = (key_d, key_hard, dock_d, panel_d), fb = (command bar, card, card+lit, lit).
@group(0) @binding(4) var fa: texture_2d<f32>;
@group(0) @binding(5) var fb: texture_2d<f32>;
@group(0) @binding(6) var wordf: texture_2d<f32>;
// The wordmark's letters: signed distance (px, negative inside), far outside its box.
fn word_d(p: vec2<f32>) -> f32 {
    if (u.word.z < 1.0) { return 1e9; }
    let uv = (p - u.word.xy) / u.word.zw;
    if (any(uv < vec2(0.0)) || any(uv > vec2(1.0))) { return 1e9; }
    return textureSampleLevel(wordf, smp, uv, 0.0).r;
}

@group(0) @binding(7) var topo_ta: texture_2d<f32>;
@group(0) @binding(8) var topo_tb: texture_2d<f32>;
// The terrain's slope at p: uphill times steepness (as key_up * steep), 0 off the map.
fn topo_up(p: vec2<f32>) -> vec2<f32> {
    if (u.topo_k.z + u.topo_k.w <= 0.0 || p.x < u.topo_k.x || p.x > u.topo_k.y || p.y > u.clip.x) { return vec2(0.0); }
    let qa = (p - u.topo_a.xy) / u.topo_a.zw;
    let qb = (p - u.topo_b.xy) / u.topo_b.zw;
    let ia = select(0.0, u.topo_k.z, all(qa > vec2(0.0)) && all(qa < vec2(1.0)));
    let ib = select(0.0, u.topo_k.w, all(qb > vec2(0.0)) && all(qb < vec2(1.0)));
    return (textureSampleLevel(topo_ta, smp, qa, 0.0).rg * ia + textureSampleLevel(topo_tb, smp, qb, 0.0).rg * ib) * stands(p);
}

fn fld_a(p: vec2<f32>) -> vec4<f32> { if (p.y > u.clip.x) { return vec4(6.0e4); } return textureSampleLevel(fa, smp, p / u.viewport, 0.0); }
fn fld_b(p: vec2<f32>) -> vec4<f32> { if (p.y > u.clip.x) { return vec4(6.0e4); } return textureSampleLevel(fb, smp, p / u.viewport, 0.0); }
// How much of its height the sheet has at p: 1 at rest, 0 on a page sliding past.
fn stands(p: vec2<f32>) -> f32 { return select(u.swell.z, u.swell.y, p.x < u.swell.x); }
fn key_d(p: vec2<f32>) -> f32 { return fld_a(p).x; }
fn tall_d(p: vec2<f32>) -> f32 {
    if (u.tall_r.y < 0.5 || p.y > u.clip.x) { return 1e9; }
    return sd_round_rect(p, (u.tall.xy + u.tall.zw) * 0.5, (u.tall.zw - u.tall.xy) * 0.5, u.tall_r.x);
}
// A twice-high card: finish 6 with height 2 (kept out of the merged key field).
fn is_tall(b: vec4<f32>) -> bool { return abs(b.z - 6.0) < 0.5 && b.y > 1.5; }
fn key_hard(p: vec2<f32>) -> f32 { return fld_a(p).y; }
fn dock_d(p: vec2<f32>) -> vec4<f32> { return vec4(fld_a(p).z, 0.0, 0.0, 0.0); }
fn panel_d(p: vec2<f32>) -> f32 { return fld_a(p).w; }
fn finish_d(p: vec2<f32>, lo: f32, hi: f32) -> f32 {
    let b = fld_b(p);
    if (lo < 2.0) { return b.x; }
    if (hi < 7.0) { return b.y; }
    return b.z;
}
const FAR: f32 = 6.0e4;

struct FieldOut { @location(0) a: vec4<f32>, @location(1) b: vec4<f32> };
// Written into Rgba16Float targets: clamp so "no shape" (1e9) stays finite.
// Drawn as tiles, each with the shapes near enough to matter in it (emboss.rs,
// `bin`): x, y (screen px), first and end index into `bins`. Elsewhere: far away.
@group(0) @binding(9) var<storage, read> bins: array<u32>;
struct TO { @builtin(position) pos: vec4<f32>, @location(0) @interpolate(flat) run: vec2<u32> };
@vertex fn vs_tile(@builtin(vertex_index) i: u32, @builtin(instance_index) t: u32) -> TO {
    var q = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0));
    let c = q[i];
    let p = vec2(f32(bins[4u * t]), f32(bins[4u * t + 1u])) + c * u.lit.w;
    var o: TO;
    o.pos = vec4(p.x / u.viewport.x * 2.0 - 1.0, 1.0 - p.y / u.viewport.y * 2.0, 0.0, 1.0);
    o.run = vec2(bins[4u * t + 2u], bins[4u * t + 3u]);
    return o;
}
@fragment fn fs_field(v: TO) -> FieldOut {
    // Half resolution: this texel's centre in screen px.
    let p = v.pos.xy * 2.0;
    // One walk over the shapes fills every field.
    var d = 1e9; var own = 1e9; var hard = 1e9;      // keys: fused, on their own, unfused
    var dock = 1e9; var blob = 1e9; var panel = 1e9;
    var bar = 1e9; var card = 1e9; var lit = 1e9;
    let kk = u.shadow * 3.0;                // 24 dp: close tiles fuse into one
    for (var n = v.run.x; n < v.run.y; n = n + 1u) {
        let i = bins[n];
        let a = shapes[3u * i];
        let b = shapes[3u * i + 1u];
        let z = b.z;
        if (z > 2.5 && z < 5.5 || z > 7.5) {
            if (z > 3.5 && z < 4.5) {
                let ld = lobe_d(p, a, b);
                if (blob > 1e8) { blob = ld; } else {
                    let h = clamp(0.5 + 0.5 * (blob - ld) / kk, 0.0, 1.0);
                    blob = mix(blob, ld, h) - kk * h * (1.0 - h);
                }
            } else if (z > 4.5 && z < 5.5) { panel = min(panel, sd_shape(p, a, b)); }
            else { dock = min(dock, sd_shape(p, a, b)); }
            continue;
        }
        let c = shapes[3u * i + 2u];
        let di = raised_d(p, a, b, c);
        if (z > 1.5 && z < 2.5) { bar = min(bar, di); continue; }
        if (z > 6.5) { lit = min(lit, di); continue; }
        if (z > 5.5) { card = min(card, di); }
        if (is_tall(b)) { continue; }
        hard = min(hard, di);
        // Smooth union: neighbouring bulges flow into each other instead of
        // meeting at a crease. Cards in a list and pills in a well keep to themselves.
        if (c.x > -1e8 || c.y < 1e8 || c.z != 1.0) { own = min(own, di); continue; }
        // The first key takes its own distance: blending against the 1e9
        // start loses f32 precision (64 px steps) and swelled that key into
        // a blocky plate.
        if (d > 1e8) { d = di; continue; }
        let hh = clamp(0.5 + 0.5 * (d - di) / kk, 0.0, 1.0);
        d = mix(d, di, hh) - kk * hh * (1.0 - hh);
    }
    // The wordmark's letters are raised like a card (on their own: no fusing).
    let wd = word_d(p);
    card = min(card, wd);
    let a = min(vec4(min(min(d, own), wd), min(hard, wd), min(dock, blob), panel), vec4(FAR));
    let b = min(vec4(bar, card, min(card, lit), lit), vec4(FAR));
    return FieldOut(a, b);
}

struct VO { @builtin(position) pos: vec4<f32> };

@vertex fn vs(@builtin(vertex_index) i: u32) -> VO {
    var p = array<vec2<f32>, 3>(vec2(-1.0, -3.0), vec2(-1.0, 1.0), vec2(3.0, 1.0));
    var o: VO;
    o.pos = vec4(p[i], 0.0, 1.0);
    return o;
}

// A shape's rounded rect with its own corner radii (b.w packs each corner's
// share of b.x as a byte, TL TR BR BL; 0 = all the same).
fn sd_shape(p: vec2<f32>, a: vec4<f32>, b: vec4<f32>) -> f32 {
    let c = (a.xy + a.zw) * 0.5;
    var r = b.x;
    let bits = bitcast<u32>(b.w);
    if (bits != 0u) {
        var sh = 0u;                                   // TL
        if (p.x >= c.x && p.y < c.y) { sh = 8u; }      // TR
        if (p.x >= c.x && p.y >= c.y) { sh = 16u; }    // BR
        if (p.x < c.x && p.y >= c.y) { sh = 24u; }     // BL
        let q = f32((bits >> sh) & 0x7fu);
        r = b.x * clamp((q - 1.0) / 126.0, 0.0, 1.0);
    }
    return sd_round_rect(p, c, (a.zw - a.xy) * 0.5, r);
}

fn sd_round_rect(p: vec2<f32>, c: vec2<f32>, hs: vec2<f32>, r: f32) -> f32 {
    let q = abs(p - c) - hs + vec2(r);
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// The paper is one taut sheet pushed up from behind (user, 2026-12-31): cards
// and keys push it to 1, the feed's + to 2. The slope is steepest at a shape's
// rim and eases out to nothing over its foot; a story is 10 dp of foot.
fn foot_px(level: f32) -> f32 { return u.shadow * 1.25 * level; }
// The sheet's lift outside a shape, 0 .. 1 at its rim.
fn lift(d: f32, level: f32) -> f32 { return pow(clamp(1.0 - d / foot_px(level), 0.0, 1.0), 2.2); }
// How steep it is there: 1 at the rim, turning over a rounded shoulder to the top.
fn steep(d: f32, level: f32) -> f32 {
    let r = u.shadow * 0.3125 * level;
    return rate(d, level) * smoothstep(-r, r, d);
}
// The one rate everything on a slope follows, 0 at the foot .. 1 at the rim and
// on top: as what's below bends (`ride`), it fades into the raised sheet.
fn rate(d: f32, level: f32) -> f32 { return pow(clamp(1.0 - d / foot_px(level), 0.0, 1.0), 1.4); }
// How far the print and content ride up the slope (px). Past the rim it settles
// slowly: a quick stop squeezes the grain into spokes.
fn ride(d: f32, level: f32) -> f32 {
    let f = foot_px(level);
    return 0.28 * f * rate(d, level) * smoothstep(-1.1 * f, 0.0, d);
}
// Uphill from a distance's gradient; it fades where two shapes' feet meet.
fn uphill(g: vec2<f32>) -> vec2<f32> { return -g / max(length(g), 1.0); }
fn key_up(p: vec2<f32>) -> vec2<f32> {
    let e = 1.5;
    return uphill(vec2(key_d(p + vec2(e, 0.0)) - key_d(p - vec2(e, 0.0)),
                       key_d(p + vec2(0.0, e)) - key_d(p - vec2(0.0, e))) / (2.0 * e));
}
// The room light on a slope (`up` scaled by its steepness), the same for every
// story: bright facing it, dark facing away, a touch darker all round.
fn slope_lit(col: vec3<f32>, up: vec2<f32>, tw: vec2<f32>, reach: f32) -> vec3<f32> {
    let s = clamp(-dot(up, tw) * mix(1.0, reach, 0.4), -1.0, 1.0);
    var c = col * (1.0 - 0.1 * min(length(up), 1.0));
    c = mix(c, vec3(1.0), max(s, 0.0) * 0.75);
    return c * (1.0 - max(-s, 0.0) * 0.38);
}
// The cup pressed into a raised top (d: its distance; toward / away: the same,
// a step toward and away from the light).
fn cup_lit(col: vec3<f32>, d: f32, toward: f32, away: f32) -> vec3<f32> {
    let isg = u.shadow * 0.2;
    let ri = u.shadow * 0.375;
    let di = 1.0 / (1.0 + exp(-(toward + ri) * 1.7 / isg));
    let li = 1.0 / (1.0 + exp(-(away + ri) * 1.7 / isg));
    let rim = 1.0 - smoothstep(0.0, u.shadow * 0.9, -d - ri);
    return mix(mix(col, col * 0.93, di * rim), vec3(1.0), li * rim * 0.25);
}
// Cards and keys: their slopes and cups.
fn keys_lit(p: vec2<f32>, col: vec3<f32>, tw: vec2<f32>, reach: f32) -> vec3<f32> { return keys_lit_at(p, key_d(p), key_up(p), col, tw, reach); }
fn keys_lit_at(p: vec2<f32>, kd: f32, up: vec2<f32>, col: vec3<f32>, tw: vec2<f32>, reach: f32) -> vec3<f32> {
    let h = stands(p);
    let c = slope_lit(col, up * steep(kd, 1.0) * h, tw, reach);
    // (The cup's shading is all in its first ~2 dp-steps: none deeper in.)
    if (kd > 0.0 || -kd - u.shadow * 0.375 > u.shadow * 0.9) { return c; }
    let io = tw * u.shadow * 0.2 * reach;
    return mix(c, cup_lit(c, kd, key_d(p + io), key_d(p - io)), h);
}
// Height of the whole sheet, for the lustre: the hill takes over from the cards.
fn height(p: vec2<f32>) -> f32 { return stands(p) * mix(prof(key_d(p)), 2.0, lift(tall_d(p), 2.0)); }
fn prof(d: f32) -> f32 {
    if (d > 0.0) { return lift(d, 1.0); }
    let s = u.shadow;
    // A flat ridge (~3 dp, the design) before the cup starts dipping.
    let q = clamp((-d - s * 0.375) / (s * 0.9), 0.0, 1.0);
    return 1.0 - 0.3 * q * q * (3.0 - 2.0 * q);
}

// A raised shape's distance. Sliding under a list's edge the sheet settles flat
// just inside it (its foot ends on the line: nothing shows past it); a squeezed
// shape's slope is that much narrower.
fn raised_d(p: vec2<f32>, a: vec4<f32>, b: vec4<f32>, c: vec4<f32>) -> f32 {
    var d = sd_shape(p, a, b);
    if (c.x > -1e8 || c.y < 1e8) {
        let e = max(c.x + foot_px(1.0) - p.y, p.y - c.y + foot_px(1.0));
        let k = u.shadow * 1.5;                        // rounded where it dips
        let h = max(k - abs(d - e), 0.0) / k;
        d = max(d, e) + h * h * k * 0.25;
    }
    return select(d, d * c.z, d > 0.0);
}
// A palette arc (finish 4): a band around centre a.xy, radius a.z, half thickness
// a.w, mid angle b.x (0 up, clockwise), half span b.y; round ends.
fn lobe_d(p: vec2<f32>, a: vec4<f32>, b: vec4<f32>) -> f32 {
    let q = p - a.xy;
    let ang = atan2(q.x, -q.y);
    var dphi = ang - b.x;
    dphi = dphi - 6.2831853 * floor((dphi + 3.14159265) / 6.2831853);
    if (abs(dphi) > b.y) {
        let e = b.x + sign(dphi) * b.y;
        return length(q - a.z * vec2(sin(e), -cos(e))) - a.w;
    }
    return abs(length(q) - a.z) - a.w;
}

// The liquid-glass body at p, gd px inside an edge whose outward normal is
// outn; tw: toward the light; sc: px per dp.
// Liquid glass, one recipe for the dock, its panels and the open folder:
// where to read the background (edge lens + slight magnification), and how
// to finish what was read (tint, thickness, lit rim, glint).
struct Warp { q: vec2<f32>, dsp: vec2<f32>, fr: f32 };
fn glass_warp(p: vec2<f32>, gd: f32, outn: vec2<f32>, sc: f32) -> Warp {
    // A lens that reaches well into the body (not just the rim), plus a
    // gentle swell across it, and a real frost (~5 dp) so what's behind blurs.
    let edge = 1.0 - smoothstep(0.0, 40.0 * sc, -gd);
    let bend = edge * edge * 44.0 * sc;
    // Both fade out past the dock's depth (~40 dp): the normal flips at a
    // box's mitre seams, so on a tall sheet a deep shift shows as triangles.
    let deep = 1.0 - smoothstep(40.0 * sc, 72.0 * sc, -gd);
    let swell = sin(clamp(-gd / (30.0 * sc), 0.0, 1.0) * 1.5708) * 6.0 * sc * deep;
    return Warp(p - outn * (bend + swell) + outn * max(gd, -40.0 * sc) * 0.06 * deep, outn * edge * edge * 3.5 * sc, 5.0 * sc);
}
fn glass_finish(raw: vec3<f32>, gd: f32, outn: vec2<f32>, tw: vec2<f32>, sc: f32) -> vec3<f32> {
    var gc = mix(raw, u.tint.rgb, max(u.tint.a, 0.0));
    let thick = smoothstep(0.0, 3.0 * sc, -gd) * (1.0 - smoothstep(3.0 * sc, 12.0 * sc, -gd));
    gc = gc * (1.0 - 0.07 * thick);
    let face = dot(outn, tw);
    let rim = 1.0 - smoothstep(0.6 * sc, 2.2 * sc, -gd);
    let lit = pow(clamp(face, 0.0, 1.0), 2.0) * 0.95 + pow(clamp(-face, 0.0, 1.0), 2.0) * 0.6 + 0.12;
    gc = mix(gc, vec3(1.0), clamp(rim * lit, 0.0, 1.0));
    let glint = (1.0 - smoothstep(2.0 * sc, 9.0 * sc, -gd)) * pow(clamp(face, 0.0, 1.0), 4.0);
    return mix(gc, vec3(1.0), glint * 0.25);
}
fn glass_body(p: vec2<f32>, gd: f32, outn: vec2<f32>, tw: vec2<f32>, sc: f32) -> vec3<f32> {
    let w = glass_warp(p, gd, outn, sc);
    let wk = wall_k_glass(w.q);
    var gc = vec3(wall_with(w.q - w.dsp, wk).r, wall_with(w.q, wk).g, wall_with(w.q + w.dsp, wk).b) * 2.0;
    // Frost: two rings of taps (12) around the lensed point.
    for (var k = 0; k < 6; k = k + 1) {
        let a = f32(k) * 1.0472;
        let o = vec2(cos(a), sin(a));
        gc += wall_with(w.q + o * w.fr, wk) * 0.5;
        gc += wall_with(w.q + vec2(o.y, -o.x) * w.fr * 0.5, wk) * 0.5;
    }
    return glass_finish(gc / 8.0, gd, outn, tw, sc);
}

// Outward normal of a distance field at p.
fn grad_n(gd_px: vec2<f32>) -> vec2<f32> { return gd_px / max(length(gd_px), 1e-5); }

// ---- Paper: hash noise in device px, so the grain is as fine as the screen. ----
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(0.1031, 0.1030));
    q = q + dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), w.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), w.x), w.y);
}
// Paper at p, as in the design mock: the surface colour with dark specks on a
// fine grid and light specks on a coarser one (each a fixed lightness step
// from the surface, so one setting looks the same on light and dark themes).
// `lift` strengthens the light specks where the room light falls (the tooth
// catching it).
fn paper(p: vec2<f32>, lift: f32) -> vec3<f32> {
    return specks(p, lift);
}
fn specks(p: vec2<f32>, lift: f32) -> vec3<f32> {
    var c = u.paper.rgb;
    if (hash(floor(p / u.cells.x)) < u.dark.a) { c = u.dark.rgb; }
    if (hash(floor(p / u.cells.y) + vec2(17.0, 41.0)) < u.light.a) { c = mix(u.paper.rgb, u.light.rgb, lift); }
    return c;
}

// Grain film at p as premultiplied colour: black or white specks, or nothing.
// `lift` scales only the light specks (the sheen catching the paper's tooth).
fn film(p: vec2<f32>, lift: f32) -> vec4<f32> {
    var c = vec4(0.0);
    if (hash(floor(p / u.cells.x)) < u.dark.a) { c = vec4(0.0, 0.0, 0.0, u.a_dark); }
    let al = min(u.a_light * lift, 0.6);
    if (hash(floor(p / u.cells.y) + vec2(17.0, 41.0)) < u.light.a) { c = vec4(al, al, al, al); }
    return c;
}

// Reflection of a long level strip light overhead (0..1) at screen point p for
// a surface with normal n (screen axes: x right, y up, z out of the glass),
// seen from an eye in front of the screen's centre; k: how glossy. Upright, the
// light's mirror image lies past the top edge, so flat paper gets only a faint
// wash; tipping the top back brings it down the screen as a brighter, tighter
// bar; rolling turns the bar and widens it on the low side.
fn spec(p: vec2<f32>, n: vec3<f32>, k: f32) -> f32 { return pow(spec_base(p, n), k); }
// The reflection's alignment with the strip light (0..1); raise to a power
// for a highlight of that sharpness (one base serves several).
fn spec_base(p: vec2<f32>, n: vec3<f32>) -> f32 {
    let vp = u.viewport;
    // From the eye to p (its length doesn't matter: only the mirrored ray's
    // direction across the strip counts, and that is scaled at the end).
    let v = vec3(p.x - vp.x * 0.5, vp.y * 0.5 - p.y, -0.8 * vp.y);
    let r = v - n * (2.0 * dot(v, n));
    // Along the strip every direction is lit: compare only across it.
    let a = u.strip_a.xyz;
    let rp = r - a * dot(r, a);
    return max(dot(rp, u.strip_l.xyz), 0.0) * inverseSqrt(dot(rp, rp));
}

// b^10, b^40, b^70: one log for the three highlights.
fn lobes(b: f32) -> vec3<f32> { return exp2(vec3(10.0, 40.0, 70.0) * log2(max(b, 1e-6))); }

fn photo_at(p: vec2<f32>) -> vec3<f32> {
    // Cover-fit the wallpaper to the viewport, centred.
    let sc = max(u.viewport.x / u.tex.x, u.viewport.y / u.tex.y);
    // Across: panned with the home pages (cells.z, 0..1), like the system's.
    let ex = u.viewport - u.tex * sc;
    let off = vec2(ex.x * u.cells.z, ex.y * 0.5);
    let uv = (p - off) / (u.tex * sc);
    return textureSampleLevel(wall, smp, uv, 0.0).rgb;
}
// 1 on the radar map's page, 0 off it (soft just outside its edges, mid-swipe).
fn on_map(p: vec2<f32>) -> f32 {
    if (u.topo_k.y <= u.topo_k.x || p.y > u.clip.x) { return 0.0; }
    return 1.0 - smoothstep(0.0, u.shadow * 3.0, max(u.topo_k.x - p.x, p.x - u.topo_k.y));
}
// The paper's light at p (tooth lift, how much wallpaper peeks through):
// smooth across a few px, so the glass computes it once for all its taps.
fn wall_k(p: vec2<f32>) -> vec2<f32> { return wall_k_raised(p, rate(key_d(p), 1.0) * stands(p)); }
// The same for glass, which isn't part of the raised sheet: no slope, only a cup's edge.
fn wall_k_glass(p: vec2<f32>) -> vec2<f32> { return wall_k_raised(p, select(0.0, stands(p), key_d(p) < 0.0)); }
fn wall_k_raised(p: vec2<f32>, raised: f32) -> vec2<f32> {
    if (!(u.paper.a > 0.5 && u.paper.a < 1.5)) { return vec2(1.0, 0.0); }
    let b = spec_base(p, vec3(0.0, 0.0, 1.0));
    let hl = lobes(b);
    let lift = 1.0 + 3.0 * (hl.x * 0.6 + hl.z * 0.4);   // tooth_lift
    if (u.has_wall < 0.5) { return vec2(lift, 0.0); }
    // The wallpaper peeks through the paper: faintly everywhere, more
    // where the room's light glares on the sheet (it follows the tilt);
    // in a key's cup the paper is pressed thicker: a quarter as much shows.
    let g = clamp(hl.y * u.sheen.z / 0.15, 0.0, 1.0);
    let cup = mix(1.0, 0.25, raised);   // fading up the slope
    // Under the app drawer's sheet the paper is thicker: less of the wallpaper shows.
    let sheet = select(1.0, 0.3, p.y > u.clip.y);
    // The map is printed on solid paper: none shows there.
    return vec2(lift, (0.05 + 0.25 * g * g) * cup * sheet * (1.0 - on_map(p)));   // flat paper (level 0) ≥ 3%; a cup (level 1) a quarter of that
}
fn wall_with(p: vec2<f32>, k: vec2<f32>) -> vec3<f32> {
    if (u.paper.a > 0.5 && u.paper.a < 1.5) {
        let pp = paper(p, k.x);
        if (u.has_wall < 0.5) { return pp; }
        return mix(pp, photo_at(p), k.y);
    }
    return mix(photo_at(p), u.wash.rgb, u.wash.a);
}
fn wall_at(p: vec2<f32>) -> vec3<f32> { return wall_with(p, wall_k(p)); }

@fragment fn fs(v: VO) -> @location(0) vec4<f32> { return fs_body(v); }
// The tall card over the UI (drawn at its marker, premultiplied): its paper
// hides what scrolls behind it, which peeks through like the wallpaper
// through flat paper; its shadow, twice as far and soft, falls on that UI.
// The twice-high hill (the feed's +). The paper is one taut sheet, pushed up
// from behind: by the cards to 1, by the hill to 2. Its height is
//   H = mix(card height, 2, w),   w = the hill's lift, 0 .. 1 at its rim,
// so its slope is (1-w) * card slope + (2-card) * hill slope: where the hill
// lifts the sheet clear, a card's edge and shadow fade out of it.
fn hill_col(p: vec2<f32>) -> vec4<f32> {
    let td = tall_d(p);
    if (td >= foot_px(2.0)) { discard; }
    let e = 1.0;
    let up = uphill(vec2(tall_d(p + vec2(e, 0.0)) - tall_d(p - vec2(e, 0.0)),
                          tall_d(p + vec2(0.0, e)) - tall_d(p - vec2(0.0, e))) / (2.0 * e));
    // One rate for everything on the slope, 0 at the foot .. 1 at the rim: as the
    // content bends (ride's curve) it fades into the sheet, and so do the cards'
    // edges and tone.
    let free = rate(td, 2.0);
    let h = stands(p);
    let rise = 2.0 - prof(key_d(p));
    let slope = up * steep(td, 2.0) * mix(rise, 1.5, free) / 1.5 * h;
    let tw = u.lit.xy;   // toward the light
    let reach = u.lit.z;
    // The print and the content ride up with the sheet.
    let q = p + up * ride(td, 2.0) * mix(rise, 1.5, free) / 1.5 * h;
    // Raised paper (a card's top, the hill's) shows a quarter of the wallpaper: as
    // the sheet lifts, all of it takes that tone, so no card outline is left.
    let kq = wall_k(q);
    let kt = vec2(kq.x, kq.y * mix(1.0, 0.25, h) / mix(1.0, 0.25, rate(key_d(q), 1.0) * h));
    let flat_paper = wall_with(q, kq);
    let top_paper = wall_with(q, kt);
    // Take the cards' own shading back out of the copy as the sheet lifts.
    let relax = clamp(mix(flat_paper, top_paper, free) / max(keys_lit(q, flat_paper, tw, reach), vec3(0.02)), vec3(0.5), vec3(2.0));
    let under = snap_at(q) * mix(vec3(1.0), relax, free);
    // Near and on the top it's paper; what's under it shows through faintly.
    var col = mix(under, top_paper, free * 0.94);
    col = slope_lit(col, slope, tw, reach);
    if (td < 0.0) {
        let io = tw * u.shadow * 0.2 * reach;
        col = mix(col, cup_lit(col, td, tall_d(p + io), tall_d(p - io)), h);
    }
    return vec4(col, 1.0);
}
// The edges of a list (EDGE_MARK): its content fades into the sheet as the
// sheet dips to go under them, at the slope's own rate. tall_r.zw = the lines.
@fragment fn fs_edge(v: VO) -> @location(0) vec4<f32> {
    let p = v.pos.xy;
    let d = max(u.tall_r.z + foot_px(1.0) - p.y, p.y - u.tall_r.w + foot_px(1.0));
    if (d <= 0.0) { discard; }
    let a = 1.0 - rate(d, 1.0);
    return vec4(body_at(p).rgb * a, a);
}
@fragment fn fs_tall(v: VO) -> @location(0) vec4<f32> { return hill_col(v.pos.xy); }
// The app drawer: the same paper (grain, glare, wallpaper peek; no keys below
// its top) at 60 %, so a little of home shows through.
@fragment fn fs_sheet(v: VO) -> @location(0) vec4<f32> { return vec4(fs_body(v).rgb, 0.6); }
fn fs_body(v: VO) -> vec4<f32> { return body_at(v.pos.xy); }
fn body_at(p: vec2<f32>) -> vec4<f32> {
    let tw = u.lit.xy;   // toward the light
    // The light's reach: ~1 at a normal hold, more as it drops (phone tilted),
    // less as it climbs overhead (phone flat).
    let reach = u.lit.z;
    let fa_ = fld_a(p);
    let fb_ = fld_b(p);
    let kd = fa_.x;
    var shift = vec2(0.0);
    var col = vec3(0.0);
    if (kd >= foot_px(1.0)) {
        // Flat paper, which is most of the screen: no slope to work out.
        col = wall_with(p, wall_k_raised(p, 0.0));
    } else {
        // Well inside a top nothing slopes either.
        var up = vec2(0.0);
        if (kd > -1.1 * foot_px(1.0)) { up = key_up(p); }
        // The print rides up the slope with the sheet: read it from further in.
        let h = stands(p);
        shift = up * ride(kd, 1.0) * h;
        col = keys_lit_at(p, kd, up, wall_with(p + shift, wall_k_raised(p, rate(kd, 1.0) * h)), tw, reach);
    }
    // The map's terrain pushes the sheet up the same way, at each contour.
    let topo = topo_up(p);
    if (any(topo != vec2(0.0))) { col = slope_lit(col, topo, tw, reach); }
    if (kd <= 0.0 && fb_.y > 0.0) {
        // The icon sits in the cup and casts a crisp shadow onto its floor,
        // away from the light (icon = key inset by its 10 dp pad).
        let sc = u.shadow / 8.0;
        let idist = key_hard(p + tw * 3.0 * sc * reach) + 10.0 * sc;
        let ish = 1.0 / (1.0 + exp(idist * 1.7 / (2.0 * sc)));
        // (A card has no icon in it: no icon shadow.)
        col = mix(col, col * 0.8, ish * stands(p));
    }
    // The command bar is pressed into the paper (the design): shadow inside
    // its lit (top) wall, a highlight along the far (bottom) one.
    let bd = fb_.x;
    if (bd < 0.0) {
        let sc = u.shadow / 8.0;
        // The walls follow the room light like the keys: the shadow falls from
        // the wall facing the light, longer as the light drops (tilt), and the
        // far wall catches a highlight, brighter in the glare.
        let bi = 1.0 / (1.0 + exp(-finish_d(p + tw * 3.0 * sc * reach, 1.5, 2.5) * 1.7 / (3.0 * sc * mix(1.0, reach, 0.5))));
        let bl = 1.0 / (1.0 + exp(-finish_d(p - tw * 2.0 * sc * reach, 1.5, 2.5) * 1.7 / (2.0 * sc)));
        let h = select(stands(p), 1.0, p.y > u.swell.w);
        col = mix(col, col * 0.8, bi * h);
        col = mix(col, vec3(1.0), h * bl * clamp(0.35 + 0.3 * reach, 0.35, 0.8));
    }
    // Small pieces raised out of a card (the Lowdown's busy times): the same slope,
    // on their own field, as the card's top would swallow them.
    let pc = fb_.w;
    if (pc < foot_px(1.0)) {
        let e = 1.5;
        let g = vec2(fld_b(p + vec2(e, 0.0)).w - fld_b(p - vec2(e, 0.0)).w, fld_b(p + vec2(0.0, e)).w - fld_b(p - vec2(0.0, e)).w) / (2.0 * e);
        col = slope_lit(col, uphill(g) * steep(pc, 1.0) * stands(p), tw, reach);
    }
    if (u.paper.a > 1.5) {
        // Grain film over the photo: the paper's own material, under the UI.
        let f = film(p + shift, tooth_lift(p));
        if (u.has_wall < 0.5) { return f; }   // over the system wallpaper: specks only
        col = col * (1.0 - f.a) + f.rgb;
    }
    // The liquid-glass dock (the design's Dock (glass)): a soft drop shadow
    // under it, then a frosted pill that bends what's behind it at its edges,
    // a white inner glow, and a white rim brightest on the side facing the light.
    let gd = fa_.z;
    if (gd < u.shadow * 15.0) {                        // (its shadow is gone by 120 dp)
        let sc = u.shadow / 8.0;                       // px per dp
        if (gd > 0.0) {
            let sdo = dock_d(p - vec2(0.0, 14.0 * sc)).x;
            let s = 1.0 / (1.0 + exp(sdo * 1.7 / (14.0 * sc)));
            col = col * (1.0 - 0.19 * s);
        } else {
            let ee = 1.0;
            let gg = vec2(dock_d(p + vec2(ee, 0.0)).x - dock_d(p - vec2(ee, 0.0)).x,
                          dock_d(p + vec2(0.0, ee)).x - dock_d(p - vec2(0.0, ee)).x);
            let outn = gg / max(length(gg), 1e-5);
            col = glass_body(p, gd, outn, tw, sc);
        }
    }
    // Dock folders: glass panels floating above the dock, casting a soft
    // shadow on it.
    let pd = fa_.w;
    if (pd < u.shadow * 15.0) {
        let sc = u.shadow / 8.0;
        if (pd > 0.0) {
            // Cast away from the light and down onto the dock (the panels float
            // ~6 dp above it): a soft contact shadow plus a wider faint one.
            let so = panel_d(p + tw * 5.0 * sc - vec2(0.0, 4.0 * sc));
            let sh = 1.0 / (1.0 + exp(so * 1.7 / (5.0 * sc)));
            let so2 = panel_d(p + tw * 9.0 * sc - vec2(0.0, 8.0 * sc));
            let sh2 = 1.0 / (1.0 + exp(so2 * 1.7 / (12.0 * sc)));
            col = col * (1.0 - 0.32 * sh) * (1.0 - 0.14 * sh2);
        } else {
            let pg = vec2(panel_d(p + vec2(1.0, 0.0)) - panel_d(p - vec2(1.0, 0.0)), panel_d(p + vec2(0.0, 1.0)) - panel_d(p - vec2(0.0, 1.0)));
            col = glass_body(p, pd, grad_n(pg), tw, sc);
        }
    }
    // Debug (files/emboss-debug): flat colours per region.
    if (u.tint.a < -1.5) { return vec4(0.0, 0.0, 0.0, 0.0); }
    if (u.tint.a < 0.0) {
        var dbg = vec3(0.0);
        if (key_d(p) < 0.0) { dbg = vec3(1.0, 1.0, 0.0); }      // merged keys: yellow
        if (key_hard(p) < 0.0) { dbg = vec3(1.0, 0.0, 0.0); }   // tiles: red
        if (dock_d(p).x < 0.0) { dbg = vec3(0.0, 1.0, 0.0); }   // dock/palette: green
        if (panel_d(p) < 0.0) { dbg = vec3(0.0, 0.0, 1.0); }    // panels: blue
        return vec4(dbg, 0.0);
    }
    // Alpha 0 marks paper: the UI fills alpha in, and the light passes use it.
    return vec4(clamp(col, vec3(0.0), vec3(1.0)), 0.0);
}

// How much the paper's light specks lift at p: up to 4x where the light falls.
fn tooth_lift(p: vec2<f32>) -> f32 {
    let s = spec(p, vec3(0.0, 0.0, 1.0), 10.0) * 0.6 + spec(p, vec3(0.0, 0.0, 1.0), 70.0) * 0.4;
    return 1.0 + 3.0 * s;
}

// ---- Over the UI: outside light. The grain stays on the paper. ----
// Raised icons are glossy (curving at their rims), the command bar is glass,
// the paper is lustre; text and other UI are left unlit for now.
@fragment fn fs_gloss(v: VO) -> @location(0) vec4<f32> {
    let p = v.pos.xy;
    if (u.tint.a < 0.0) { return vec4(0.0); }   // debug: no light passes
    // The widgets' own UI (the lowdown's text, the wordmark) takes the same
    // soft lustre as the paper they sit on.
    if (finish_d(p, 5.5, 7.5) < 0.0) {
        let n0 = vec3(0.0, 0.0, 1.0);
        let sb_ = spec_base(p, n0);
        let s0 = (pow(sb_, 10.0) * 0.6 + pow(sb_, 70.0) * 0.4) * u.sheen.z * 0.1;
        return vec4(vec3(s0), 0.0);
    }
    // Off the keys nothing is glossed: skip the shape loop and the blend.
    if (key_hard(p) > 0.0) { discard; }
    var d = 1e9;
    var fin = 0.0;
    var c = vec2(0.0);
    var hs = vec2(0.0);
    var rr = 0.0;
    for (var i = 0u; i < u.runs.x; i = i + 1u) {
        let b = shapes[3u * i + 1u];
        if (b.z > 1.5) { continue; }           // glass/dock/cards: lit in the paper and lustre passes
        let a = shapes[3u * i];
        let ci = (a.xy + a.zw) * 0.5;
        let hi = (a.zw - a.xy) * 0.5;
        let di = sd_round_rect(p, ci, hi, b.x);
        if (di < d) { d = di; fin = b.z; c = ci; hs = hi; rr = b.x; }
    }
    // Only the known shapes for now; text and other UI are left unlit.
    if (d > 0.0) { discard; }
    var n = vec3(0.0, 0.0, 1.0);
    var glass = false;
    {
        // A raised tile: flat in the middle, curving over a rim of a few px,
        // so edges facing the light catch a bright line.
        // The icon is its own glossy object sitting in the paper's cup (the
        // cup and ridge are the background, lit as lustre): a flat face with
        // a slight rim, measured from the icon's own edge (the key is padded
        // PAD px past it).
        let pad = u.band * 0.2;
        let di = d + pad;
        if (di > 0.0) { return vec4(0.0); }
        let e = 1.0;
        let gx = sd_round_rect(p + vec2(e, 0.0), c, hs - vec2(pad), max(rr - pad, 0.0)) - sd_round_rect(p - vec2(e, 0.0), c, hs - vec2(pad), max(rr - pad, 0.0));
        let gy = sd_round_rect(p + vec2(0.0, e), c, hs - vec2(pad), max(rr - pad, 0.0)) - sd_round_rect(p - vec2(0.0, e), c, hs - vec2(pad), max(rr - pad, 0.0));
        let out = normalize(vec2(gx, -gy) + vec2(1e-5));          // outward, y up
        let rim = max(3.0, u.band * 0.1);
        let t = clamp(1.0 + di / rim, 0.0, 1.0);
        n = normalize(vec3(out * t * t * 1.5, 1.0));
        glass = fin > 1.5;
    }
    let k = select(160.0, 420.0, glass);
    let peak = select(0.22, 0.34, glass);
    let s = (spec(p, n, k) * peak + spec(p, n, 12.0) * peak * 0.15) * u.sheen.z / 0.15;
    return vec4(vec3(s), 0.0);
}

// The paper: lustre, tilted by the bumps' slopes.
fn glass_d(p: vec2<f32>) -> f32 { return min(dock_d(p).x, panel_d(p)); }

// The glare on glass: sharp on its flat top, a bright line where its edge curves
// (out: outward at the edge, ed: distance to it).
fn glare(p: vec2<f32>, ed: f32, out: vec2<f32>) -> f32 {
    let t = clamp(1.0 + ed / (1.25 * u.shadow), 0.0, 1.0);
    let sb_ = spec_base(p, normalize(vec3(out.x, -out.y, 0.0) * t * t * 2.0 + vec3(0.0, 0.0, 1.0)));
    return (pow(sb_, 420.0) * 0.7 + pow(sb_, 60.0) * 0.3) * 0.35 * u.sheen.z / 0.15;
}
// The room light on the sheet at p: lustre on paper, glare on its glass (the dock).
fn sheen_at(p: vec2<f32>, fa_: vec4<f32>) -> f32 {
    let gd = min(fa_.z, fa_.w);
    if (gd < 0.0) {
        var out = vec2(0.0);
        // Only the outer 10 dp curve; the rest of the top is flat.
        if (gd > -1.25 * u.shadow) {
            out = grad_n(vec2(glass_d(p + vec2(1.0, 0.0)) - glass_d(p - vec2(1.0, 0.0)),
                              glass_d(p + vec2(0.0, 1.0)) - glass_d(p - vec2(0.0, 1.0))));
        }
        return glare(p, gd, out);
    }
    var g = topo_up(p) * 2.2 / foot_px(1.0);
    // Flat paper and the floor of a cup have no slope.
    if ((fa_.x < foot_px(1.0) + 2.0 && fa_.x > -u.shadow * 1.275 - 2.0) || tall_d(p) < foot_px(2.0) + 2.0) {
        g += vec2(height(p + vec2(1.5, 0.0)) - height(p - vec2(1.5, 0.0)),
                  height(p + vec2(0.0, 1.5)) - height(p - vec2(0.0, 1.5))) / 3.0;
    }
    let hl = lobes(spec_base(p, normalize(vec3(-g.x, g.y, 1.0))));
    return (hl.x * 0.6 + hl.z * 0.4) * u.sheen.z * 0.14;   // a soft sheen, well under the glass's glare
}
// The floating glass's own glare (menus, sheets, the folder palette): its wells
// and pills curve too.
fn float_glare(p: vec2<f32>, fd: f32) -> f32 {
    var out = vec2(0.0);
    var ed = fd;
    if (fd > -1.25 * u.shadow) {
        out = grad_n(vec2(float_d(p + vec2(1.0, 0.0)) - float_d(p - vec2(1.0, 0.0)),
                          float_d(p + vec2(0.0, 1.0)) - float_d(p - vec2(0.0, 1.0))));
    }
    let wd = well_d(p);
    if (wd < 0.0) { ed = wd; out = -sd_n(p, 0); }
    let bd = bead_d(p);
    if (bd < 0.0) { ed = bd; out = sd_n(p, 1); }
    return glare(p, ed, out);
}

// Near the floating glass, which takes its own glare.
@fragment fn fs_lustre_float(v: VO) -> @location(0) vec4<f32> {
    let p = v.pos.xy;
    if (u.tint.a < 0.0) { discard; }   // debug: no light passes
    let fd = float_d(p);
    if (fd < 0.0) { return vec4(vec3(float_glare(p, fd)), 1.0); }
    return vec4(vec3(sheen_at(p, fld_a(p))), 1.0);
}
@fragment fn fs_lustre(v: VO) -> @location(0) vec4<f32> {
    let p = v.pos.xy;
    if (u.tint.a < 0.0) { discard; }
    return vec4(vec3(sheen_at(p, fld_a(p))), 1.0);
}
// Opaque sheet: alpha back to 1 after the light passes have read it.
@fragment fn fs_fix(v: VO) -> @location(0) vec4<f32> {
    return vec4(0.0, 0.0, 0.0, 1.0);
}

// ---- Floating glass (the open folder): drawn mid-frame over a copy of what
// was drawn so far, so the home icons and keys under it bend through it. ----
@group(1) @binding(0) var snap: texture_2d<f32>;

fn snap_at(p: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(snap, smp, clamp(p, vec2(0.5), u.viewport - 0.5) / u.viewport, 0.0).rgb;
}

// The kept copy of everything under the glass, as it was (alpha: the UI's coverage).
@fragment fn fs_back(v: VO) -> @location(0) vec4<f32> { return textureLoad(snap, vec2<i32>(v.pos.xy), 0); }

// The palette's arcs (smooth-merged) and the glass cards (finish 8).
fn float_d(p: vec2<f32>) -> f32 {
    var blob = 1e9;
    var pill = 1e9;
    let k = u.shadow * 3.0;
    for (var i = u.runs.w; i < u.count; i = i + 1u) {
        let a = shapes[3u * i];
        let b = shapes[3u * i + 1u];
        if (b.z > 7.5) { pill = min(pill, sd_shape(p, a, b)); continue; }
        let d = lobe_d(p, a, b);
        if (blob > 1e8) { blob = d; } else {
            let h = clamp(0.5 + 0.5 * (blob - d) / k, 0.0, 1.0);
            blob = mix(blob, d, h) - k * h * (1.0 - h);
        }
    }
    return min(blob, pill);
}

// Raised glass pills sitting on floating glass (finish 8, height -2).
fn bead_d(p: vec2<f32>) -> f32 {
    var d = 1e9;
    var wd = 1e9;
    if (u.runs.w > u.runs.z) { wd = well_d(p); }
    for (var i = u.runs.z; i < u.runs.w; i = i + 1u) {
        // A pill riding in a well (the third vector's w) is trimmed to the well; one on open glass (a button) isn't.
        let di = sd_shape(p, shapes[3u * i], shapes[3u * i + 1u]);
        d = min(d, select(di, max(di, wd + 2.0), shapes[3u * i + 2u].w > 0.5));
    }
    return d;
}

// Wells pressed into the floating glass (finish 8, height -1): inset tracks.
fn well_d(p: vec2<f32>) -> f32 {
    var d = 1e9;
    for (var i = u.runs.y; i < u.runs.z; i = i + 1u) { d = min(d, sd_shape(p, shapes[3u * i], shapes[3u * i + 1u])); }
    return d;
}

fn sd_n(p: vec2<f32>, k: i32) -> vec2<f32> {
    if (k == 0) {
        return grad_n(vec2(well_d(p + vec2(1.0, 0.0)) - well_d(p - vec2(1.0, 0.0)), well_d(p + vec2(0.0, 1.0)) - well_d(p - vec2(0.0, 1.0))));
    }
    return grad_n(vec2(bead_d(p + vec2(1.0, 0.0)) - bead_d(p - vec2(1.0, 0.0)), bead_d(p + vec2(0.0, 1.0)) - bead_d(p - vec2(0.0, 1.0))));
}
// The glass (lens, frost, rim) over the frame copy for a distance + normal.
fn glass_at(p: vec2<f32>, d: f32, n: vec2<f32>, tw: vec2<f32>, sc: f32) -> vec3<f32> {
    let ww = glass_warp(p, d, n, sc);
    var wc = vec3(snap_at(ww.q - ww.dsp).r, snap_at(ww.q).g, snap_at(ww.q + ww.dsp).b) * 2.0;
    for (var k = 0; k < 6; k = k + 1) {
        let a = f32(k) * 1.0472;
        let o = vec2(cos(a), sin(a));
        wc += snap_at(ww.q + o * ww.fr) * 0.5;
        wc += snap_at(ww.q + vec2(o.y, -o.x) * ww.fr * 0.5) * 0.5;
    }
    return glass_finish(wc / 8.0, d, n, tw, sc);
}

@fragment fn fs_float(v: VO) -> @location(0) vec4<f32> {
    let p = v.pos.xy;
    let gd = float_d(p);
    let sc = u.shadow / 8.0;
    let tw = u.lit.xy;   // toward the light
    if (gd > 0.5) { discard; }
    if (u.tint.a < -0.5) { return vec4(1.0, 0.0, 0.0, 1.0); }   // debug: the floating glass in red
    // Past 72 dp in nothing bends: the edge's direction isn't needed.
    var outn = vec2(0.0);
    if (gd > -72.0 * sc) {
        outn = grad_n(vec2(float_d(p + vec2(1.0, 0.0)) - float_d(p - vec2(1.0, 0.0)),
                           float_d(p + vec2(0.0, 1.0)) - float_d(p - vec2(0.0, 1.0))));
    }
    // The dock's glass (glass_warp / glass_finish), reading the frame copy.
    let w = glass_warp(p, gd, outn, sc);
    var gc: vec3<f32>;
    if (gd > -40.0 * sc) {
        gc = vec3(snap_at(w.q - w.dsp).r, snap_at(w.q).g, snap_at(w.q + w.dsp).b) * 2.0;
        // Frost: two rings of taps (12) around the lensed point.
        for (var k = 0; k < 6; k = k + 1) {
            let a = f32(k) * 1.0472;
            let o = vec2(cos(a), sin(a));
            gc += snap_at(w.q + o * w.fr) * 0.5;
            gc += snap_at(w.q + vec2(o.y, -o.x) * w.fr * 0.5) * 0.5;
        }
        gc = glass_finish(gc / 8.0, gd, outn, tw, sc);
    } else {
        // Thick glass shows 7 % of what's behind (below): four taps blur that enough.
        let o = vec2(0.92, 0.38) * w.fr * 0.75;
        let n = vec2(o.y, -o.x);
        gc = (snap_at(w.q + o) + snap_at(w.q - o) + snap_at(w.q + n) + snap_at(w.q - n)) * 0.25;
        gc = mix(gc, u.tint.rgb, max(u.tint.a, 0.0));
    }
    // Thick glass: past the dock's depth (a sheet, a menu) the glass clouds
    // toward the paper's colour, so its own text reads over what's behind.
    let deep = smoothstep(8.0 * sc, 40.0 * sc, -gd);
    let milk = select(u.wash.rgb, u.paper.rgb, u.paper.a > 0.5);
    gc = mix(gc, milk, 0.93 * deep);
    // An inset well: the same glass, its lens and rim turned inward (the
    // normal flipped), so it reads as a dip in the glass, not a bump.
    let wd = well_d(p);
    if (wd < 0.5) {
        // Deeper: the well's lens and rim at a larger scale, plus the shade
        // its light-side lip casts down onto the floor.
        let ws = sc * 1.8;
        var wc = glass_at(p, wd, -sd_n(p, 0), tw, ws);
        wc = min(wc, vec3(1.0));   // the lips' shade is a UI overlay (it covers the contents too)
        // The pill's shadow on the floor, cast away from the light.
        let so = bead_d(p + tw * 4.0 * sc - vec2(0.0, 4.0 * sc));
        let ps = 1.0 / (1.0 + exp(so * 1.7 / (6.0 * sc)));
        wc = wc * (1.0 - 0.3 * ps);
        // In thick glass the well clouds like the sheet (a touch clearer, so the dip still reads).
        wc = mix(wc, milk * 0.97, 0.85 * deep);
        gc = mix(gc, wc, clamp(0.5 - wd, 0.0, 1.0));
    }
    // A raised pill on it: the same glass again, normal outward.
    let bd = bead_d(p);
    if (bd > 0.0 && bd < 56.0 * sc && wd > 0.5) {
        // A pill standing on the open glass (a sheet's button) casts a shadow on it.
        let so = bead_d(p + tw * 4.0 * sc - vec2(0.0, 4.0 * sc));
        gc = gc * (1.0 - 0.25 / (1.0 + exp(so * 1.7 / (6.0 * sc))));
    }
    if (bd < 0.5) {
        var bc = glass_at(p, bd, sd_n(p, 1), tw, sc);
        // On thick glass the pill clouds like the sheet, but a little clearer, so it reads as a raised piece.
        bc = mix(bc, milk, 0.75 * deep);
        // The ends' shade (on pill and labels alike) is a UI overlay.
        gc = mix(gc, bc, clamp(0.5 - bd, 0.0, 1.0));
    }
    // Antialiased edge; alpha 1 = "fully the glass" (the blend uses it).
    let cov = clamp(0.5 - gd, 0.0, 1.0);
    return vec4(gc, cov);
}

// The floating glass's shadow pass: darken what's beneath by the shadow.
@fragment fn fs_float_shadow(v: VO) -> @location(0) vec4<f32> {
    let p = v.pos.xy;
    let sc = u.shadow / 8.0;
    let tw = u.lit.xy;   // toward the light
    if (float_d(p) < 0.0) { discard; }
    let so = float_d(p + tw * 6.0 * sc - vec2(0.0, 6.0 * sc));
    let s = 1.0 / (1.0 + exp(so * 1.7 / (10.0 * sc)));
    if (s < 0.004) { discard; }
    return vec4(0.0, 0.0, 0.0, s * 0.22);
}
