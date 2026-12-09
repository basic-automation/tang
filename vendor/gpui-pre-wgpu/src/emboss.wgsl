// Tang prototype: wallpaper raised into soft bumps under shapes (see emboss.rs).
struct U {
    viewport: vec2<f32>,
    tex: vec2<f32>,
    count: u32,
    band: f32,
    refract: f32,
    shade: f32,
    shadow: f32,
    _p0: f32, _p1: f32, _p2: f32,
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

fn wall_at(p: vec2<f32>) -> vec3<f32> {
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
    return vec4(clamp(col, vec3(0.0), vec3(1.0)), 1.0);
}
