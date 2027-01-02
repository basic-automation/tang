//! Tang prototype: the wallpaper drawn by the renderer itself, pushed up into soft
//! bumps under given shapes (home icons, cards) as if a printed sheet were raised
//! from below. Desktop only for now. The app sets the wallpaper and the shapes from
//! any thread ([`set_wallpaper`], [`set_shapes`]); the renderer draws the sheet
//! first in every frame while a wallpaper is set.

use std::sync::{Arc, Mutex};

/// A raised shape in device pixels: l, t, r, b, corner radius, height (px).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: [f32; 4],
    pub radius: f32,
    pub height: f32,
    pub finish: Finish,
    /// Each corner's radius as a share of `radius` (TL, TR, BR, BL); all 1 = uniform.
    pub corners: [f32; 4],
    /// Top and bottom lines (px) a raised card slides under: it settles flat
    /// just inside them. [`Shape::OPEN`] = none.
    pub clip: [f32; 2],
    /// How much narrower than usual the slope is (1 = the usual width).
    pub squeeze: f32,
}

impl Shape {
    pub const OPEN: [f32; 2] = [-1e9, 1e9];
}

/// How a raised shape's surface takes the light (the paper itself is satin).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Finish {
    /// Glossy tile (icons, folders): a sharp highlight and a bright rim on
    /// the edges facing the light. No paper grain.
    #[default]
    Gloss,
    /// Glass (dock, command bar): sharper and brighter still.
    Glass,
    /// The liquid-glass dock body: frosted, refracting pill drawn in the paper
    /// pass (the dock's icons sit on it).
    Dock,
    /// One lobe of a glass palette (an open folder): a circle in the rect,
    /// smoothly merged with the other lobes into one blob.
    Lobe,
    /// A floating glass panel (a dock folder), above the dock's glass.
    Panel,
    /// A raised paper card (the lowdown): raised like a key, flat on top (no cup).
    Card,
    /// A small piece raised out of a raised card (the Lowdown's busy times).
    Lit,
    /// Floating glass drawn over the UI (the open folder's name pill).
    Float,
}

/// Look of the sheet; px values are device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Width of the slope around each shape.
    pub band: f32,
    /// How far the slope bends the print (px per unit of slope).
    pub refract: f32,
    /// Strength of the light and shade on slopes.
    pub shade: f32,
    /// Cast shadow offset (down-right).
    pub shadow: f32,
    /// Draw a procedural paper / frosted-glass sheet of this colour (linear 0..1
    /// sRGB values) instead of the wallpaper image.
    pub paper: Option<[f32; 3]>,
    /// Paper specks: a darker and a lighter colour (rgb) and how many pixels
    /// each covers (0..1), on cells `fine` and `coarse` px across.
    pub dark: [f32; 4],
    pub light: [f32; 4],
    pub fine: f32,
    pub coarse: f32,
    /// Grain as a film over the wallpaper (or, with no wallpaper image, over
    /// whatever is behind the window): specks are black and white at these
    /// opacities [dark, light] instead of solid colours.
    pub grain_over: bool,
    pub alphas: [f32; 2],
    /// Lustre sheen from a strip light fixed in the room: `light` is the
    /// direction up to it in screen axes (x right, y up, z out of the glass;
    /// from the gravity sensor), `sheen` the peak strength (0..1). The grain
    /// shows more inside it.
    pub up: [f32; 3],
    pub sheen: f32,
    /// Glass tint: rgb, and how much of it (0..1).
    pub tint: [f32; 4],
    /// Wash over a photo wallpaper: theme background rgb, amount.
    pub wash: [f32; 4],
}

impl Default for Look {
    fn default() -> Self { Look { band: 30.0, refract: 18.0, shade: 0.9, shadow: 10.0, paper: None, dark: [0.0; 4], light: [0.0; 4], fine: 1.0, coarse: 3.0, grain_over: false, alphas: [0.0; 2], up: [0.0, 0.7, 0.7], sheen: 0.0, tint: [1.0, 1.0, 1.0, 0.12], wash: [0.0; 4] } }
}

#[derive(Default)]
struct State {
    wall: Option<(u32, u32, Arc<Vec<u8>>, u64)>,
    shapes: Vec<Shape>,
    look: Look,
    /// The wordmark's letters as a signed distance field (device px, negative
    /// inside): (x, y, w, h, f16 bits, generation). Raised like a card.
    word: Option<(f32, f32, u32, u32, Arc<Vec<u16>>, u64)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// RGBA8 wallpaper, `w`×`h`; `None` turns the sheet off.
pub fn set_wallpaper(img: Option<(u32, u32, Vec<u8>)>) {
    let mut s = STATE.lock().unwrap();
    let st = s.get_or_insert_with(State::default);
    st.wall = img.map(|(w, h, px)| (w, h, Arc::new(px), GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
}

/// Marker quads (border colour) painted over the whole window right before and right
/// after content that fades as one: what lies between them is drawn at `set_fade`'s
/// alpha. So a drawing that is kept (not painted again) can still fade.
pub const FADE_FROM: [f32; 3] = [0.577350, 0.618034, 0.301030];
pub const FADE_TO: [f32; 3] = [0.618034, 0.577350, 0.301030];
static FADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Test builds (TANG_KEEP_CHECK): this frame's content between the markers was drawn
/// anew and must equal the last frame's, or a kept drawing would have been out of date.
pub static SAME_AS_LAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_fade(a: f32) { FADE.store(a.to_bits(), std::sync::atomic::Ordering::Relaxed) }
pub(crate) fn fade() -> f32 { f32::from_bits(FADE.load(std::sync::atomic::Ordering::Relaxed)).clamp(0.0, 1.0) }

/// The wordmark's letters, raised like a card: a `w`×`h` signed distance field
/// (device px, negative inside) placed at (`x`, `y`). `None` removes them.
/// Call only when it changes: each call re-uploads.
static WORD_DX: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Slide the raised word sideways by `dx` px (its page's swipe offset),
/// without re-rasterising its field.
pub fn set_word_dx(dx: f32) { WORD_DX.store(dx.to_bits(), std::sync::atomic::Ordering::Relaxed) }

/// Show the wordmark's field at this place (px), or not at all. Hidden, the field
/// is kept, so showing it again costs nothing.
pub fn place_word(at: Option<(f32, f32)>) {
    WORD_ON.store(at.is_some(), std::sync::atomic::Ordering::Relaxed);
    let Some((x, y)) = at else { return };
    if let Some(w) = STATE.lock().unwrap().as_mut().and_then(|s| s.word.as_mut()) { (w.0, w.1) = (x, y); }
}
static WORD_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn set_word(word: Option<(f32, f32, u32, u32, Vec<f32>)>) {
    let mut s = STATE.lock().unwrap();
    let st = s.get_or_insert_with(State::default);
    st.word = word.map(|(x, y, w, h, d)| (x, y, w, h, Arc::new(d.iter().map(|&v| f16_bits(v)).collect()), GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
}

/// f32 → IEEE half bits (round toward zero; fine for distances in px).
fn f16_bits(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let e = ((b >> 23) & 0xff) as i32 - 127 + 15;
    if e <= 0 { return sign; }
    if e >= 31 { return sign | 0x7bff; }
    sign | ((e as u16) << 10) | ((b >> 13) & 0x3ff) as u16
}

/// The shapes to raise this frame. Returns `true` if they changed.
pub fn set_shapes(shapes: Vec<Shape>) -> bool {
    let mut s = STATE.lock().unwrap();
    let st = s.get_or_insert_with(State::default);
    if st.shapes == shapes { return false }
    st.shapes = shapes;
    true
}

/// A relief pressed up from under the paper (the radar map's terrain): per texel
/// two signed bytes, the uphill direction times the steepness.
#[derive(Clone)]
pub struct Topo {
    pub size: (u32, u32),
    pub data: Arc<Vec<u8>>,
    /// Where it lies (x, y, w, h, device px) and how strongly it shows, 0..1.
    pub rect: [f32; 4],
    pub alpha: f32,
}
static TOPO: Mutex<([Option<Topo>; 2], [f32; 2])> = Mutex::new(([None, None], [0.0, 0.0]));
/// The reliefs under the sheet this frame (two: one fades into the next), shown
/// between `clip` (left, right, device px), where the paper is solid: no wallpaper
/// peeks through the map. Set while painting; cleared by `clear_topo`.
pub fn set_topo(t: [Option<Topo>; 2], clip: [f32; 2]) { *TOPO.lock().unwrap() = (t, clip) }
/// A new frame starts with a flat sheet; whoever shows a relief paints it again.
pub fn clear_topo() {
    let mut g = TOPO.lock().unwrap();
    for t in g.0.iter_mut().flatten() { t.alpha = 0.0 }
    g.1 = [0.0, 0.0];
}

/// Home-page pan of the wallpaper (Android's wallpaper x offset, 0..1):
/// Tang's own copy scrolls like the system wallpaper under it.
static PAN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f00_0000);
/// The border colour (h, s, l) of the marker quad an open folder paints: the
/// renderer draws the floating glass there, over a copy of the frame so far.
pub const FLOAT_MARK: [f32; 3] = [0.314159, 0.271828, 0.161803];

/// The renderer can draw floating glass (its surface allows the frame copy).
static FLOAT_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn float_ok() -> bool { FLOAT_OK.load(std::sync::atomic::Ordering::Relaxed) }
pub(crate) fn set_float_ok(v: bool) { FLOAT_OK.store(v, std::sync::atomic::Ordering::Relaxed) }

/// The border colour (h, s, l) of the marker quad the app drawer paints
/// under its content: the renderer draws the paper there (inside the
/// marker's bounds), with no keys or glass below its top edge.
pub const SHEET_MARK: [f32; 3] = [0.271828, 0.314159, 0.161803];
/// The border colour (h, s, l) of the marker quad a twice-high card (the
/// feed's +) paints under its own content: the renderer lays that card's paper
/// and shadow there, over whatever was drawn before it.
pub const TALL_MARK: [f32; 3] = [0.141421, 0.173205, 0.223607];
/// The border colour (h, s, l) of the marker quad laid over a scrolling list on
/// the paper: its content fades into the sheet at the list's top and bottom.
pub const EDGE_MARK: [f32; 3] = [0.264575, 0.331662, 0.360555];
static EDGE: Mutex<(f32, f32)> = Mutex::new((-1e9, 1e9));
/// The lines (px) of that list's edges; ±1e9 where the window ends it.
pub(crate) fn set_edge(lines: Option<(f32, f32)>) { *EDGE.lock().unwrap() = lines.unwrap_or((-1e9, 1e9)); }
static SHEET: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x7f7f_ffff);
static SHEET_PEEK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x7f7f_ffff);
/// Top edge (device px) of the drawer's sheet: the wallpaper shows less below it.
pub fn set_sheet_peek(y: Option<f32>) { SHEET_PEEK.store(y.unwrap_or(f32::MAX).to_bits(), std::sync::atomic::Ordering::Relaxed); }
/// Top edge (device px) of the paper sheet drawn at SHEET_MARK; shapes vanish below it.
pub fn set_sheet_top(y: Option<f32>) { SHEET.store(y.unwrap_or(f32::MAX).to_bits(), std::sync::atomic::Ordering::Relaxed); }
/// Pages swiping past each other: the seam between them (px), how high the raised
/// items left and right of it still stand (0 .. 1), and the y below which wells
/// (the command bar) belong to no page.
pub fn set_swell(v: [f32; 4]) { *SWELL.lock().unwrap() = v }
static SWELL: Mutex<[f32; 4]> = Mutex::new([0.0, 1.0, 1.0, 0.0]);
pub fn set_pan(x: f32) { PAN.store(x.clamp(0.0, 1.0).to_bits(), std::sync::atomic::Ordering::Relaxed); }

pub fn set_look(look: Look) {
    STATE.lock().unwrap().get_or_insert_with(State::default).look = look;
}

const MAX_SHAPES: usize = 128;

pub(crate) struct Gpu {
    pipeline: wgpu::RenderPipeline,
    /// The app drawer's paper: the same sheet at 60 % over what's behind it.
    sheet: wgpu::RenderPipeline,
    /// Outside light over the UI, in two passes split by the frame's alpha:
    /// the paper pass leaves alpha 0 and the UI fills it in (to each glyph's
    /// edge), so `gloss` lights what the UI drew and `lustre` the paper; then
    /// `fix` sets alpha back to 1 when the sheet is opaque.
    gloss: wgpu::RenderPipeline,
    lustre: [wgpu::RenderPipeline; 2],
    lustre_opaque: [wgpu::RenderPipeline; 2],
    #[allow(dead_code)]
    fix: wgpu::RenderPipeline,
    opaque: bool,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    shapes: wgpu::Buffer,
    sampler: wgpu::Sampler,
    tex: Option<(u64, wgpu::Texture, wgpu::BindGroup)>,
    /// The wordmark's distance field and the generation it holds (0: blank).
    word_tex: Option<(u64, wgpu::Texture)>,
    /// The reliefs (the address of the data each holds; 0: a flat 1×1).
    topo_tex: [Option<(usize, wgpu::Texture)>; 2],
    /// Distance fields (fa, fb) at the viewport size, and what they were drawn from.
    field: Option<((u32, u32), wgpu::Texture, wgpu::Texture)>,
    field_key: Vec<f32>,
    field_dirty: bool,
    /// The floating glass's reach this frame: one rect per group of near pieces.
    pub(crate) float_rects: Vec<Rect>,
    glass_rects: Vec<Rect>,
    shade_rects: Vec<Rect>,
    field_pipe: wgpu::RenderPipeline,
    field_layout: wgpu::BindGroupLayout,
    field_bg: Option<wgpu::BindGroup>,
    /// The field's tiles (see `bin`) and how many.
    bins: wgpu::Buffer,
    tiles: u32,
    /// Where the gloss can land this frame.
    gloss_rect: Rect,
    float: wgpu::RenderPipeline,
    float_shadow: wgpu::RenderPipeline,
    tall: wgpu::RenderPipeline,
    edge: wgpu::RenderPipeline,
    snap_layout: wgpu::BindGroupLayout,
    snap: Option<((u32, u32), wgpu::Texture, wgpu::BindGroup)>,
    back: wgpu::RenderPipeline,
    /// What the sheet under the UI is drawn from this frame, but for the light.
    base_key: Vec<u32>,
    base_up: [f32; 3],
    /// What the whole-frame copy in `snap` was made from, and its light.
    kept: Option<(Vec<u8>, [f32; 3])>,
    last: Vec<u8>,
}

/// What to do about the frame copy under the floating glass.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Keep { Kept, Whole, Lens }

/// x, y, w, h in px, inside the viewport.
pub(crate) type Rect = (u32, u32, u32, u32);
/// The side of a field tile, px.
const TILE: u32 = 96;
const MAX_BINS: usize = 64 * 1024;

fn clip_rect([x0, y0, x1, y1]: [f32; 4], vp: (u32, u32)) -> Rect {
    let (x0, y0) = (x0.clamp(0.0, vp.0 as f32).floor(), y0.clamp(0.0, vp.1 as f32).floor());
    let (x1, y1) = (x1.clamp(x0, vp.0 as f32).ceil(), y1.clamp(y0, vp.1 as f32).ceil());
    (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32)
}
/// What's left of the viewport around `holes` (which don't overlap), as rects.
fn around(holes: &[Rect], vp: (u32, u32)) -> Vec<Rect> {
    let mut ys: Vec<u32> = holes.iter().flat_map(|h| [h.1, h.1 + h.3]).chain([0, vp.1]).collect();
    ys.sort_unstable();
    ys.dedup();
    let mut out = Vec::new();
    for b in ys.windows(2) {
        let mut row: Vec<Rect> = holes.iter().filter(|h| h.1 <= b[0] && h.1 + h.3 >= b[1]).copied().collect();
        row.sort_unstable();
        let mut x = 0;
        for h in row { if h.0 > x { out.push((x, b[0], h.0 - x, b[1] - b[0])); } x = h.0 + h.2; }
        if x < vp.0 { out.push((x, b[0], vp.0 - x, b[1] - b[0])); }
    }
    out
}
fn overlap(a: Rect, b: Rect) -> Option<Rect> {
    let (x0, y0) = (a.0.max(b.0), a.1.max(b.1));
    let (x1, y1) = ((a.0 + a.2).min(b.0 + b.2), (a.1 + a.3).min(b.1 + b.3));
    (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
}
fn grow(r: [f32; 4], m: f32) -> [f32; 4] { [r[0] - m, r[1] - m, r[2] + m, r[3] + m] }
fn touch(a: [f32; 4], b: [f32; 4]) -> bool { a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] }
fn join(a: [f32; 4], b: [f32; 4]) -> [f32; 4] { [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])] }
/// A shape's box (a palette arc's: its whole ring).
fn bounds(sh: &Shape) -> [f32; 4] {
    if sh.finish == Finish::Lobe { let e = sh.rect[2] + sh.rect[3]; [sh.rect[0] - e, sh.rect[1] - e, sh.rect[0] + e, sh.rect[1] + e] } else { sh.rect }
}

/// The field's tiles: (x, y, first, end) each, then the lists those point into: the
/// shapes that can matter in a tile. Past its foot, and what it fuses with, paper is
/// flat whatever the distance; the dock's and the panels' shadows reach further.
fn bin(shapes: &[(Shape, f32)], word: Option<[f32; 4]>, dp: f32, vp: (u32, u32)) -> (Vec<u32>, u32) {
    let boxes: Vec<[f32; 4]> = shapes.iter().map(|(s, _)| {
        let far = matches!(s.finish, Finish::Dock | Finish::Lobe | Finish::Panel | Finish::Float);
        grow(bounds(s), if far { 144.0 } else { 56.0 } * dp)
    }).collect();
    let (mut tiles, mut lists) = (Vec::new(), Vec::new());
    for y in (0..vp.1).step_by(TILE as usize) {
        for x in (0..vp.0).step_by(TILE as usize) {
            let t = [x as f32, y as f32, (x + TILE) as f32, (y + TILE) as f32];
            let from = lists.len() as u32;
            lists.extend(boxes.iter().enumerate().filter(|(_, b)| touch(t, **b)).map(|(i, _)| i as u32));
            if lists.len() as u32 > from || word.is_some_and(|w| touch(t, grow(w, 2.0))) { tiles.push([x, y, from, lists.len() as u32]); }
        }
    }
    let base = tiles.len() as u32 * 4;
    let mut out: Vec<u32> = tiles.iter().flat_map(|&[x, y, a, b]| [x, y, a + base, b + base]).collect();
    out.extend(lists);
    (out, tiles.len() as u32)
}

impl Gpu {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("emboss"),
            source: wgpu::ShaderSource::Wgsl(include_str!("emboss.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("emboss"),
            entries: &[
                entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
                entry(1, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }),
                entry(2, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(3, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(4, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(5, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(6, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(7, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(8, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("emboss"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("emboss"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let mk = |label: &str, entry: &str, blend: Option<wgpu::BlendState>, mask: wgpu::ColorWrites| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: mask })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // Light is added, weighted by the UI's coverage (dst alpha) or its inverse.
        let add = |f| Some(wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: f, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        });
        let gloss = mk("emboss-gloss", "fs_gloss", add(wgpu::BlendFactor::DstAlpha), wgpu::ColorWrites::COLOR);
        // Opaque sheets: the lustre also sets alpha to 1 (no separate fix pass).
        // Each comes twice: plain, and for near the floating glass.
        let seal = Some(wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::OneMinusDstAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::Zero, operation: wgpu::BlendOperation::Add },
        });
        let lustre = ["fs_lustre", "fs_lustre_float"].map(|e| mk("emboss-lustre", e, add(wgpu::BlendFactor::OneMinusDstAlpha), wgpu::ColorWrites::COLOR));
        let lustre_opaque = ["fs_lustre", "fs_lustre_float"].map(|e| mk("emboss-lustre-opaque", e, seal, wgpu::ColorWrites::ALL));
        let fix = mk("emboss-fix", "fs_fix", None, wgpu::ColorWrites::ALPHA);
        let sheet = mk("emboss-sheet", "fs_sheet", Some(wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add }, alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add } }), wgpu::ColorWrites::COLOR);
        let snap_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("emboss-snap"),
            entries: &[entry(0, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false })],
        });
        let pl2 = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("emboss-float"), bind_group_layouts: &[Some(&layout), Some(&snap_layout)], immediate_size: 0 });
        let mk2 = |label: &str, entry: &str, blend: Option<wgpu::BlendState>, mask: wgpu::ColorWrites| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pl2),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: mask })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // Glass over the copy: colour by coverage; alpha set to 0 under the
        // glass so the lustre pass gives it the glass glare (like the dock).
        let over = Some(wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
        });
        let back = mk2("emboss-back", "fs_back", None, wgpu::ColorWrites::ALL);
        let float = mk2("emboss-float", "fs_float", over, wgpu::ColorWrites::ALL);
        let tall_p = Some(wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        });
        let edge = mk("emboss-edge", "fs_edge", tall_p, wgpu::ColorWrites::COLOR);
        let tall = mk2("emboss-tall", "fs_tall", tall_p, wgpu::ColorWrites::COLOR);
        let shade = Some(wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        });
        let float_shadow = mk2("emboss-float-shadow", "fs_float_shadow", shade, wgpu::ColorWrites::COLOR);
        let field_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("emboss-field"),
            entries: &[
                wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ..entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }) },
                entry(1, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }),
                entry(3, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(6, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ..entry(9, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }) },
            ],
        });
        let fpl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("emboss-field"), bind_group_layouts: &[Some(&field_layout)], immediate_size: 0 });
        let ft = Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba16Float, blend: None, write_mask: wgpu::ColorWrites::ALL });
        let field_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("emboss-field"),
            layout: Some(&fpl),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_tile"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_field"), targets: &[ft.clone(), ft], compilation_options: Default::default() }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor { label: Some("emboss-u"), size: 352, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let shapes = device.create_buffer(&wgpu::BufferDescriptor { label: Some("emboss-s"), size: (MAX_SHAPES * 48) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bins = device.create_buffer(&wgpu::BufferDescriptor { label: Some("emboss-bins"), size: (MAX_BINS * 4) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default()
        });
        Gpu { pipeline, sheet, gloss, lustre, lustre_opaque, fix, opaque: false, layout, uniforms, shapes, sampler, tex: None, float, float_shadow, tall, edge, snap_layout, snap: None, back, base_key: Vec::new(), base_up: [0.0; 3], kept: None, last: Vec::new(),
            field: None, field_key: Vec::new(), field_dirty: true, float_rects: Vec::new(), glass_rects: Vec::new(), shade_rects: Vec::new(), bins, tiles: 0, gloss_rect: (0, 0, 0, 0), field_pipe, field_layout, field_bg: None, word_tex: None, topo_tex: [None, None] }
    }

    /// Upload this frame's state; `true` when there is a sheet to draw.
    pub(crate) fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, viewport: (u32, u32)) -> bool {
        let s = STATE.lock().unwrap();
        let Some(st) = s.as_ref() else { return false };
        // Paper needs no image: a 1×1 stand-in keeps the bind group whole.
        static BLANK: std::sync::OnceLock<(u32, u32, Arc<Vec<u8>>, u64)> = std::sync::OnceLock::new();
        let blank = BLANK.get_or_init(|| (1, 1, Arc::new(vec![255; 4]), 0));
        let Some((w, h, px, g0)) = st.wall.as_ref().or((st.look.paper.is_some() || st.look.grain_over).then_some(blank)) else { self.tex = None; return false };
        let mut rebind = false;
        if self.field.as_ref().map(|f| f.0) != Some(viewport) {
            let mk = |label| device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label), size: wgpu::Extent3d { width: (viewport.0 / 2).max(1), height: (viewport.1 / 2).max(1), depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1,
                dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[],
            });
            self.field = Some((viewport, mk("emboss-fa"), mk("emboss-fb")));
            self.field_dirty = true;
            rebind = true;
        }
        // The wordmark's field (a 1×1 far-away stand-in when there is none).
        let wg = st.word.as_ref().map_or(0, |w| w.5);
        if self.word_tex.as_ref().map(|t| t.0) != Some(wg) {
            static FAR1: std::sync::OnceLock<Arc<Vec<u16>>> = std::sync::OnceLock::new();
            let far = FAR1.get_or_init(|| Arc::new(vec![f16_bits(6.0e4)]));
            let (ww, wh, wd) = st.word.as_ref().map_or((1, 1, far), |w| (w.2, w.3, &w.4));
            let size = wgpu::Extent3d { width: ww, height: wh, depth_or_array_layers: 1 };
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("emboss-word"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R16Float, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
            });
            let bytes: Vec<u8> = wd.iter().flat_map(|v| v.to_le_bytes()).collect();
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &bytes, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2 * ww), rows_per_image: Some(wh) }, size);
            self.word_tex = Some((wg, t));
            self.field_dirty = true;
            rebind = true;
        }
        let topo = TOPO.lock().unwrap().clone();
        let mut regroup = rebind;
        for (slot, t) in self.topo_tex.iter_mut().zip(&topo.0) {
            let id = t.as_ref().map_or(0, |t| Arc::as_ptr(&t.data) as usize);
            if slot.as_ref().is_some_and(|s| s.0 == id) { continue }
            let (tw, th, px) = t.as_ref().map_or((1, 1, &[0u8, 0][..]), |t| (t.size.0, t.size.1, &t.data[..]));
            let size = wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 };
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("emboss-topo"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg8Snorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                px, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2 * tw), rows_per_image: Some(th) }, size);
            *slot = Some((id, tex));
            regroup = true;
        }
        if rebind || self.field_bg.is_none() {
            let wv = self.word_tex.as_ref().unwrap().1.create_view(&Default::default());
            self.field_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("emboss-field"), layout: &self.field_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniforms.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: self.shapes.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&wv) },
                    wgpu::BindGroupEntry { binding: 9, resource: self.bins.as_entire_binding() },
                ],
            }));
        }
        if regroup || self.tex.as_ref().map(|t| t.0) != Some(*g0) {
            // The wallpaper itself is uploaded only when it changed.
            let kept = self.tex.take().filter(|t| t.0 == *g0).map(|t| t.1);
            let tex = kept.unwrap_or_else(|| {
            let size = wgpu::Extent3d { width: *w, height: *h, depth_or_array_layers: 1 };
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("emboss-wall"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                px, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(*h) }, size);
            tex
            });
            let [ta, tb] = [0, 1].map(|i| self.topo_tex[i].as_ref().unwrap().1.create_view(&Default::default()));
            let view = tex.create_view(&Default::default());
            let f = self.field.as_ref().unwrap();
            let (fav, fbv) = (f.1.create_view(&Default::default()), f.2.create_view(&Default::default()));
            let wv = self.word_tex.as_ref().unwrap().1.create_view(&Default::default());
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("emboss"), layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniforms.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: self.shapes.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&fav) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&fbv) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&wv) },
                    wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&ta) },
                    wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&tb) },
                ],
            });
            self.tex = Some((*g0, tex, bg));
        }
        let n = st.shapes.len().min(MAX_SHAPES);
        let mut data: Vec<f32> = Vec::with_capacity(n.max(1) * 12);
        // Sorted by kind, so each effect walks only its own shapes: keys and cards, the
        // rest the fields hold, then (drawn later, over the UI) wells, pills, glass.
        let float = float_ok();
        let kind = |sh: &Shape| match sh.finish {
            Finish::Gloss => 0,
            Finish::Card if sh.height <= 1.5 => 0,
            Finish::Float if float && sh.height < -1.5 => 3,
            Finish::Float if float && sh.height < -0.5 => 2,
            Finish::Float | Finish::Lobe if float => 4,
            _ => 1,
        };
        let mut sorted: Vec<(Shape, f32)> = st.shapes[..n].iter().map(|s| (s.clone(), 0.0)).collect();
        sorted.sort_by_key(|(s, _)| kind(s));
        let upto = |k: i32| sorted.iter().filter(|(s, _)| kind(s) <= k).count();
        let runs = [upto(0) as u32, upto(1) as u32, upto(2) as u32, upto(3) as u32];
        // Does a pill ride in a well (its centre inside one)?
        let wells: Vec<Shape> = sorted[runs[1] as usize..runs[2] as usize].iter().map(|s| s.0.clone()).collect();
        for (s, riding) in &mut sorted[runs[2] as usize..runs[3] as usize] {
            let c = [(s.rect[0] + s.rect[2]) * 0.5, (s.rect[1] + s.rect[3]) * 0.5];
            *riding = if wells.iter().any(|w| inside(c, w.rect, w.radius)) { 1.0 } else { 0.0 };
        }
        for (sh, riding) in &sorted { data.extend_from_slice(&sh.rect); data.extend_from_slice(&[sh.radius, sh.height, match sh.finish { Finish::Gloss => 1.0, Finish::Glass => 2.0, Finish::Dock => 3.0, Finish::Lobe => 4.0, Finish::Panel => 5.0, Finish::Card => 6.0, Finish::Lit => 7.0, Finish::Float => 8.0 }, pack_corners(sh.corners), sh.clip[0], sh.clip[1], sh.squeeze, *riding]); }
        if data.is_empty() { data.resize(12, 0.0) }
        queue.write_buffer(&self.shapes, 0, bytemuck_f32(&data));
        self.opaque = st.wall.is_some() || (st.look.paper.is_some() && !st.look.grain_over);
        let l = st.look;
        let pc = l.paper.unwrap_or([0.0; 3]);
        // Rows the floating glass covers (clip.zw), so the lustre pass only
        // looks for it there.
        let (mut fy0, mut fy1) = (1e9f32, -1e9f32);
        for sh in &st.shapes[..n] {
            match sh.finish {
                Finish::Float => { fy0 = fy0.min(sh.rect[1]); fy1 = fy1.max(sh.rect[3]); }
                Finish::Lobe => { let e = sh.rect[2] + sh.rect[3]; fy0 = fy0.min(sh.rect[1] - e); fy1 = fy1.max(sh.rect[1] + e); }
                _ => {}
            }
        }
        if !float_ok() { (fy0, fy1) = (1e9, -1e9); }
        // The floating glass: pieces that come near each other share a rect.
        let glass = &sorted[runs[3] as usize..];
        let group = |m: f32| {
            let mut rects: Vec<[f32; 4]> = Vec::new();
            for (sh, _) in glass {
                let b = grow(bounds(sh), m * l.shadow / 8.0);
                let mut b = [b[0].floor(), b[1].floor(), b[2].ceil(), b[3].ceil()];
                while let Some(i) = rects.iter().position(|q| touch(*q, b)) { b = join(b, rects.swap_remove(i)); }
                rects.push(b);
            }
            rects.into_iter().map(|q| clip_rect(q, viewport)).filter(|q| q.2 > 0 && q.3 > 0).collect::<Vec<Rect>>()
        };
        // What its lens reads, and the glass itself (fused pieces bulge a few dp).
        self.float_rects = group(64.0);
        self.glass_rects = group(8.0);
        // Its shadow (gone 40 dp out), less the inside of each pane, where there is none.
        let mut holes: Vec<Rect> = Vec::new();
        for (sh, _) in glass.iter().filter(|(s, _)| s.finish == Finish::Float) {
            let [x0, y0, x1, y1] = grow(sh.rect, -(sh.radius + 2.0));
            if x1 - x0 < 8.0 || y1 - y0 < 8.0 { continue }
            let h = clip_rect([x0.ceil(), y0.ceil(), x1.floor(), y1.floor()], viewport);
            if h.2 > 0 && h.3 > 0 && !holes.iter().any(|q| overlap(*q, h).is_some()) { holes.push(h); }
        }
        let open = around(&holes, viewport);
        self.shade_rects = group(40.0).iter().flat_map(|q| open.iter().filter_map(|o| overlap(*q, *o))).collect();
        let wdx = f32::from_bits(WORD_DX.load(std::sync::atomic::Ordering::Relaxed)).round();
        let wr = st.word.as_ref().filter(|_| WORD_ON.load(std::sync::atomic::Ordering::Relaxed)).map_or([0.0; 4], |w| [w.0 + wdx, w.1, w.2 as f32, w.3 as f32]);
        let word_box = (wr[2] >= 1.0).then(|| [wr[0], wr[1], wr[0] + wr[2], wr[1] + wr[3]]);
        // The gloss lands on keys, cards, the lit widgets and the wordmark.
        self.gloss_rect = sorted.iter().filter(|(s, _)| matches!(s.finish, Finish::Gloss | Finish::Card | Finish::Lit)).map(|(s, _)| s.rect).chain(word_box)
            .reduce(join).map_or((0, 0, 0, 0), |b| clip_rect(grow(b, 2.0), viewport));
        // The fields depend on the shapes, the wordmark's place and the floating-glass
        // flag (not on the floating glass, which is worked out where it's drawn).
        let mut key = data[..runs[1] as usize * 12].to_vec();
        key.extend(wr);
        key.push(if float { 1.0 } else { 0.0 });
        if key != self.field_key { self.field_key = key; self.field_dirty = true; }
        if self.field_dirty {
            let (mut b, n) = bin(&sorted[..runs[1] as usize], word_box, l.shadow / 8.0, viewport);
            b.truncate(MAX_BINS);
            if b.is_empty() { b.push(0) }
            self.tiles = n;
            // SAFETY: u32 has no padding; any byte view of it is valid.
            queue.write_buffer(&self.bins, 0, unsafe { std::slice::from_raw_parts(b.as_ptr() as *const u8, b.len() * 4) });
        }
        let (tr, trr) = st.shapes[..n].iter().find(|sh| matches!(sh.finish, Finish::Card) && sh.height > 1.5).map_or(([0.0; 4], [0.0; 4]), |sh| (sh.rect, [sh.radius, 1.0, 0.0, 0.0]));
        // The list on show: the lines its content fades at.
        let mut trr = trr;
        (trr[2], trr[3]) = *EDGE.lock().unwrap();
        let tp = |i: usize| topo.0[i].as_ref().map_or(([0.0f32, 0.0, 1.0, 1.0], 0.0f32), |t| (t.rect, t.alpha));
        let ((ra, aa), (rb, ab)) = (tp(0), tp(1));
        let (tw, reach, strip_a, strip_l) = light(l.up);
        let rb_ = runs.map(f32::from_bits);
        let sw = *SWELL.lock().unwrap();
        let u: [f32; 88] = [viewport.0 as f32, viewport.1 as f32, *w as f32, *h as f32, f32::from_bits(n as u32), l.band, l.refract, l.shade,
            l.shadow, l.alphas[0], l.alphas[1], if st.wall.is_some() { 1.0 } else { 0.0 },
            pc[0], pc[1], pc[2], if l.grain_over { 2.0 } else if l.paper.is_some() { 1.0 } else { 0.0 },
            l.dark[0], l.dark[1], l.dark[2], l.dark[3], l.light[0], l.light[1], l.light[2], l.light[3],
            l.fine, l.coarse, f32::from_bits(PAN.load(std::sync::atomic::Ordering::Relaxed)), if float_ok() { 1.0 } else { 0.0 }, l.up[0], l.up[1], l.sheen, l.up[2], l.tint[0], l.tint[1], l.tint[2], l.tint[3], l.wash[0], l.wash[1], l.wash[2], l.wash[3], f32::from_bits(SHEET.load(std::sync::atomic::Ordering::Relaxed)), f32::from_bits(SHEET_PEEK.load(std::sync::atomic::Ordering::Relaxed)), fy0, fy1, wr[0], wr[1], wr[2], wr[3], tr[0], tr[1], tr[2], tr[3], trr[0], trr[1], trr[2], trr[3],
            ra[0], ra[1], ra[2], ra[3], rb[0], rb[1], rb[2], rb[3], topo.1[0], topo.1[1], aa, ab,
            tw[0], tw[1], reach, TILE as f32, strip_a[0], strip_a[1], strip_a[2], 0.0, strip_l[0], strip_l[1], strip_l[2], 0.0, rb_[0], rb_[1], rb_[2], rb_[3], sw[0], sw[1], sw[2], sw[3]];
        queue.write_buffer(&self.uniforms, 0, bytemuck_f32(&u));
        // Left out: the floating glass's own numbers (shape counts, its rows) and the light.
        self.base_key.clear();
        self.base_key.extend(u.iter().enumerate().filter(|(i, _)| !matches!(i, 4 | 28 | 29 | 31 | 42 | 43 | 68..=70 | 72..=83)).map(|(_, v)| v.to_bits()));
        self.base_key.extend(&runs[..2]);
        self.base_key.extend([*g0, wg, topo.0[0].as_ref().map_or(0, |t| Arc::as_ptr(&t.data) as usize as u64), topo.0[1].as_ref().map_or(0, |t| Arc::as_ptr(&t.data) as usize as u64)].iter().flat_map(|v| [*v as u32, (*v >> 32) as u32]));
        self.base_key.extend(data[..runs[1] as usize * 12].iter().map(|v| v.to_bits()));
        self.base_up = l.up;
        true
    }

    /// Redraw the distance fields if the shapes changed (before the main pass).
    pub(crate) fn draw_field(&mut self, encoder: &mut wgpu::CommandEncoder, prof: Option<&crate::prof::Prof>) {
        if !self.field_dirty { return }
        let Some((_, fa, fb)) = self.field.as_ref() else { return };
        let (av, bv) = (fa.create_view(&Default::default()), fb.create_view(&Default::default()));
        let att = |v| Some(wgpu::RenderPassColorAttachment { view: v, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 6.0e4, g: 6.0e4, b: 6.0e4, a: 6.0e4 }), store: wgpu::StoreOp::Store }, depth_slice: None });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("emboss-field"), color_attachments: &[att(&av), att(&bv)], timestamp_writes: prof.and_then(|p| p.pass("field")), ..Default::default() });
        pass.set_pipeline(&self.field_pipe);
        let Some(fbg) = self.field_bg.as_ref() else { return };
        pass.set_bind_group(0, fbg, &[]);
        pass.draw(0..6, 0..self.tiles);
        drop(pass);
        self.field_dirty = false;
    }

    /// The drawer's see-through paper (inside the scissor the caller set).
    pub(crate) fn draw_sheet(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some((_, _, bg)) = self.tex.as_ref() else { return };
        pass.set_pipeline(&self.sheet);
        pass.set_bind_group(0, bg, &[]);
        pass.draw(0..3, 0..1);
    }

    /// The list's content fading into the sheet at its edges (scissored to the list).
    pub(crate) fn draw_edges(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some((_, _, bg)) = self.tex.as_ref() else { return };
        pass.set_pipeline(&self.edge);
        pass.set_bind_group(0, bg, &[]);
        pass.draw(0..3, 0..1);
    }

    /// The twice-high hill, bending the copied frame (after `snap_target` was filled).
    pub(crate) fn draw_tall(&self, pass: &mut wgpu::RenderPass<'_>) {
        let (Some((_, _, bg)), Some((_, _, sbg))) = (self.tex.as_ref(), self.snap.as_ref()) else { return };
        pass.set_pipeline(&self.tall);
        pass.set_bind_group(0, bg, &[]);
        pass.set_bind_group(1, sbg, &[]);
        pass.draw(0..3, 0..1);
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some((_, _, bg)) = self.tex.as_ref() else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bg, &[]);
        pass.draw(0..3, 0..1);
    }

    /// A texture to copy the frame into for the floating glass (made on size change).
    pub(crate) fn snap_target(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat, size: (u32, u32)) -> &wgpu::Texture {
        if self.snap.as_ref().map(|s| s.0) != Some(size) {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("emboss-snap"), size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1,
                dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
            });
            let view = tex.create_view(&Default::default());
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("emboss-snap"), layout: &self.snap_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
            });
            self.snap = Some((size, tex, bg));
            self.kept = None;
        }
        &self.snap.as_ref().unwrap().1
    }

    /// Is the whole-frame copy still what lies under the glass? `ui` is the UI below it.
    /// A light turned by less than 0.75° counts as the same: nobody sees that step
    /// through a menu, and a held phone is never quite still.
    pub(crate) fn back_kept(&mut self, ui: &[u8]) -> Keep {
        let mut now: Vec<u8> = self.base_key.iter().flat_map(|v| v.to_ne_bytes()).collect();
        now.extend_from_slice(ui);
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let up = self.base_up;
        let lit = |k: [f32; 3]| dot(k, up) >= 0.999_914 * (dot(k, k) * dot(up, up)).sqrt();
        if self.kept.as_ref().is_some_and(|(k, u)| lit(*u) && *k == now) { self.last = now; return Keep::Kept }
        // Just opened, or settled again: worth a whole copy. While it keeps
        // changing (a drag) only what the lens reads is copied.
        let fresh = self.last.is_empty() || self.last == now;
        self.last.clone_from(&now);
        self.kept = fresh.then_some((now, up));
        if fresh { Keep::Whole } else { Keep::Lens }
    }

    /// The copy in `snap` is no longer (only) what lies under the glass.
    pub(crate) fn back_lost(&mut self) { self.kept = None; self.last.clear() }

    /// The kept copy, in place of everything under the glass.
    pub(crate) fn draw_back(&self, pass: &mut wgpu::RenderPass<'_>) {
        let (Some((_, _, bg)), Some((_, _, sbg))) = (self.tex.as_ref(), self.snap.as_ref()) else { return };
        pass.set_bind_group(0, bg, &[]);
        pass.set_bind_group(1, sbg, &[]);
        pass.set_pipeline(&self.back);
        pass.draw(0..3, 0..1);
    }

    pub(crate) fn snap_tex(&self) -> Option<&wgpu::Texture> { self.snap.as_ref().map(|s| &s.1) }

    /// The floating glass over the copied frame (after `snap_target` was filled).
    pub(crate) fn draw_float(&self, pass: &mut wgpu::RenderPass<'_>) {
        let (Some((_, _, bg)), Some((_, _, sbg))) = (self.tex.as_ref(), self.snap.as_ref()) else { return };
        pass.set_bind_group(0, bg, &[]);
        pass.set_bind_group(1, sbg, &[]);
        for (pipe, rects) in [(&self.float_shadow, &self.shade_rects), (&self.float, &self.glass_rects)] {
            pass.set_pipeline(pipe);
            for &(x, y, w, h) in rects {
                pass.set_scissor_rect(x, y, w, h);
                pass.draw(0..3, 0..1);
            }
        }
    }

    /// The light and grain pass, after the UI.
    pub(crate) fn draw_over(&self, pass: &mut wgpu::RenderPass<'_>, viewport: (u32, u32)) {
        let Some((_, _, bg)) = self.tex.as_ref() else { return };
        pass.set_bind_group(0, bg, &[]);
        let (x, y, w, h) = self.gloss_rect;
        if w > 0 && h > 0 {
            pass.set_scissor_rect(x, y, w, h);
            pass.set_pipeline(&self.gloss);
            pass.draw(0..3, 0..1);
        }
        let [plain, near] = if self.opaque { &self.lustre_opaque } else { &self.lustre };
        for (pipe, rects) in [(near, &self.glass_rects), (plain, &around(&self.glass_rects, viewport))] {
            pass.set_pipeline(pipe);
            for &(x, y, w, h) in rects {
                pass.set_scissor_rect(x, y, w, h);
                pass.draw(0..3, 0..1);
            }
        }
        pass.set_scissor_rect(0, 0, viewport.0, viewport.1);
    }
}

/// Is `c` inside the rounded rect?
fn inside(c: [f32; 2], r: [f32; 4], rad: f32) -> bool {
    let q = [0, 1].map(|i| (c[i] - (r[i] + r[i + 2]) * 0.5).abs() - (r[i + 2] - r[i]) * 0.5 + rad);
    q[0].max(0.0).hypot(q[1].max(0.0)) + q[0].max(q[1]).min(0.0) - rad < 0.0
}

/// The room light for a frame, from the direction up to it (screen axes, y up):
/// toward it on screen (y down) and its reach, for shadows and slopes; then, for
/// the sheen, the strip light's axis and its direction square to that axis.
fn light(up: [f32; 3]) -> ([f32; 2], f32, [f32; 3], [f32; 3]) {
    let norm = |v: [f32; 3]| { let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9); v.map(|x| x / n) };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let g = norm(up);
    let lxy = g[0].hypot(g[1]);
    let tw = if lxy > 0.02 { [g[0] / lxy, -g[1] / lxy] } else { [-0.7071, 0.7071] };
    // ~1 at a normal hold, more as the light drops (phone tilted), less overhead (flat).
    let reach = (lxy / 0.7).clamp(0.4, 1.6);
    // The light hangs above and in front of the viewer: "up" turned 45° toward
    // the viewer, so the bar crosses the middle with the phone at 45° (most
    // grips are 30–60°), enters at the top near 13° and leaves the bottom near 77°.
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let l = norm([g[0], g[1] * k - g[2] * k, g[1] * k + g[2] * k]);
    // The strip runs across the screen, turned by the phone's real roll angle
    // (sideways tilt against the rest of gravity), 2:1. (Taking it from `l` spun it
    // wildly: at a 45° grip it points out of the screen, so a 1–2° roll swung the
    // strip a quarter turn.)
    let roll = 2.0 * g[0].atan2(g[1].hypot(g[2]).max(1e-4));
    let a = [roll.cos(), -roll.sin(), 0.0];
    let d = dot(l, a);
    (tw, reach, a, norm([l[0] - a[0] * d, l[1] - a[1] * d, l[2] - a[2] * d]))
}

/// Four corner shares packed as bytes into an f32's bits (0 = uniform).
fn pack_corners(c: [f32; 4]) -> f32 {
    if c.iter().all(|&v| v >= 0.999) { return 0.0 }
    // 7 bits a corner (1..=127), so the word is never a NaN pattern's worry.
    let q = |v: f32| ((v.clamp(0.0, 1.0) * 126.0).round() as u32) + 1;
    f32::from_bits(q(c[0]) | q(c[1]) << 8 | q(c[2]) << 16 | q(c[3]) << 24)
}

fn bytemuck_f32(v: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding; any byte view of it is valid.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn around_covers_each_pixel_once() {
        let (vp, holes) = ((40, 50), [(0, 5, 10, 10), (20, 10, 20, 15), (3, 30, 7, 20)]);
        let mut n = vec![0; 40 * 50];
        for (x, y, w, h) in around(&holes, vp).into_iter().chain(holes) { for j in y..y + h { for i in x..x + w { n[(j * 40 + i) as usize] += 1; } } }
        assert!(n.iter().all(|&c| c == 1));
        assert_eq!(around(&[], vp), vec![(0, 0, 40, 50)]);
    }
}
