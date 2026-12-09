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
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> shapes: array<vec4<f32>>;
@group(0) @binding(2) var wall: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;

struct VO { @builtin(position) pos: vec4<f32> };

@vertex fn vs(@builtin(vertex_index) i: u32) -> VO {
    var p = array<vec2<f32>, 3>(vec2(-1.0, -3.0), vec2(-1.0, 1.0), vec2(3.0, 1.0));
    var o: VO;
    o.pos = vec4(p[i], 0.0, 1.0);
    return o;
}

fn sd_round_rect(p: vec2<f32>, c: vec2<f32>, hs: vec2<f32>, r: f32) -> f32 {
    let q = abs(p - c) - hs + vec2(r);
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Height of the sheet at p: flat away from shapes, a smooth shoulder over `band`
// px around each shape's edge (a third inside it, two thirds outside), flat on top.
fn height(p: vec2<f32>) -> f32 {
    var h = 0.0;
    for (var i = 0u; i < u.count; i = i + 1u) {
        let a = shapes[2u * i];
        let b = shapes[2u * i + 1u];
        let c = (a.xy + a.zw) * 0.5;
        let hs = (a.zw - a.xy) * 0.5;
        let d = sd_round_rect(p, c, hs, b.x);
        let x = clamp((u.band * 0.66 - d) / u.band, 0.0, 1.0);
        let e = x * x * (3.0 - 2.0 * x);
        h = max(h, b.y * e);
    }
    return h;
}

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
fn paper(p: vec2<f32>) -> vec3<f32> {
    var c = u.paper.rgb;
    if (hash(floor(p / u.cells.x)) < u.dark.a) { c = u.dark.rgb; }
    if (hash(floor(p / u.cells.y) + vec2(17.0, 41.0)) < u.light.a) { c = u.light.rgb; }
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

// Lustre sheen at p (0..1): the reflection of a long horizontal strip light
// overhead, seen from an eye in front of the screen's centre. Upright, the
// reflection lies past the top edge, so only a faint wide wash reaches the
// glass; tipping the top back brings it down the screen as a brighter, tighter
// bar; rolling left or right turns the bar and widens it on the low side.
fn sheen_at(p: vec2<f32>) -> f32 {
    let vp = u.viewport;
    let up = normalize(vec3(u.sheen.x, u.sheen.y, u.sheen.w));
    // Screen point in px, y up, centred; eye ~0.8 screen heights out.
    let pt = vec3(p.x - vp.x * 0.5, vp.y * 0.5 - p.y, 0.0);
    let eye = vec3(0.0, 0.0, vp.y * 0.8);
    let v = normalize(eye - pt);
    let r = vec3(-v.x, -v.y, v.z);              // view ray mirrored in the glass
    // The strip runs level in the room: across the screen, perpendicular to up.
    var a = cross(up, vec3(0.0, 0.0, 1.0));
    if (length(a) < 0.05) { a = vec3(1.0, 0.0, 0.0); }
    a = normalize(a);
    // Along the strip every direction is lit: compare only across it.
    let rp = normalize(r - a * dot(r, a));
    let lp = normalize(up - a * dot(up, a));
    let c = max(dot(rp, lp), 0.0);
    // A tight bar, a soft glow around it, and a faint wash that is all an
    // upright phone shows.
    return pow(c, 60.0) * 0.8 + pow(c, 6.0) * 0.2 + c * c * 0.3;
}

fn wall_at(p: vec2<f32>) -> vec3<f32> {
    if (u.paper.a > 0.5 && u.paper.a < 1.5) { return paper(p); }
    // Cover-fit the wallpaper to the viewport, centred.
    let sc = max(u.viewport.x / u.tex.x, u.viewport.y / u.tex.y);
    let off = (u.viewport - u.tex * sc) * 0.5;
    let uv = (p - off) / (u.tex * sc);
    return textureSampleLevel(wall, smp, uv, 0.0).rgb;
}

@fragment fn fs(v: VO) -> @location(0) vec4<f32> {
    let p = v.pos.xy;
    let e = 1.5;
    let h0 = height(p);
    let g = vec2(height(p + vec2(e, 0.0)) - height(p - vec2(e, 0.0)),
                 height(p + vec2(0.0, e)) - height(p - vec2(0.0, e))) / (2.0 * e);
    // The print stretches over the slope: read it from further in on the way up.
    var col = wall_at(p + g * u.refract);
    // Light from the top left.
    let n = normalize(vec3(-g.x, -g.y, 0.55));
    let l = normalize(vec3(-0.55, -0.75, 0.9));
    let flat_light = l.z / length(vec3(0.0, 0.0, 1.0));
    let diff = dot(n, l) - dot(vec3(0.0, 0.0, 1.0), l);
    // Lighten toward white on lit slopes, darken toward black on shaded ones, so
    // pale paper still shows its rims instead of clipping.
    let k = clamp(diff * u.shade, -1.0, 1.0);
    col = select(col * (1.0 + k), col + (vec3(1.0) - col) * k * 0.6, k > 0.0);
    // Soft cast shadow down-right of raised parts.
    let o = vec2(0.6, 0.8) * u.shadow;
    var occl = 0.0;
    occl = occl + max(height(p - o) - h0, 0.0);
    occl = occl + max(height(p - o * 0.5) - h0, 0.0);
    let maxh = max(1.0, u.shadow);
    col = col * (1.0 - clamp(occl / (maxh * 2.0), 0.0, 1.0) * 0.28);
    // Lustre sheen: a broad soft highlight where the room light reflects (it
    // moves with the phone's tilt), brighter on slopes facing it.
    let s = sheen_at(p) * u.sheen.z * clamp(1.0 + diff * 2.0, 0.0, 2.0);
    if (u.paper.a > 1.5) {
        // The film is read where the print is read, so it bends with the bumps.
        // Lustre paper shows its tooth mostly in the sheen: grain x(1 + 4s/strength).
        // Only the light specks lift in the sheen; the dark ones stay as they are.
        let f = film(p + g * u.refract, clamp(1.0 + 4.0 * s / max(u.sheen.z, 0.001), 1.0, 5.0));
        if (u.has_wall < 0.5) {   // over the system wallpaper: specks and sheen only
            let a = clamp(f.a + s * (1.0 - f.a), 0.0, 1.0);
            return vec4(f.rgb + vec3(s) * (1.0 - f.a), a);
        }
        col = col * (1.0 - f.a) + f.rgb;
    }
    // Colour dodge: the sheen brightens in proportion to what's there, so
    // colours keep their hue and darks stay dark.
    col = col / max(vec3(1.0 - s), vec3(0.05));
    return vec4(clamp(col, vec3(0.0), vec3(1.0)), 1.0);
}
