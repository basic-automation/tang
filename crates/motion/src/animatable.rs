//! Values a spring or tween can drive: up to four independent f32 lanes.

pub const LANES: usize = 4;

pub trait Animatable: Copy + 'static {
    const DIM: usize;
    fn to_lanes(self) -> [f32; LANES];
    fn from_lanes(l: [f32; LANES]) -> Self;
    /// `a + (b − a)·t`, lane-wise (t may overshoot).
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        let (a, b) = (a.to_lanes(), b.to_lanes());
        let mut o = [0.0; LANES];
        for i in 0..Self::DIM {
            o[i] = a[i] + (b[i] - a[i]) * t;
        }
        Self::from_lanes(o)
    }
}

impl Animatable for f32 {
    const DIM: usize = 1;
    fn to_lanes(self) -> [f32; LANES] {
        [self, 0.0, 0.0, 0.0]
    }
    fn from_lanes(l: [f32; LANES]) -> Self {
        l[0]
    }
}

impl Animatable for [f32; 2] {
    const DIM: usize = 2;
    fn to_lanes(self) -> [f32; LANES] {
        [self[0], self[1], 0.0, 0.0]
    }
    fn from_lanes(l: [f32; LANES]) -> Self {
        [l[0], l[1]]
    }
}

impl Animatable for [f32; 3] {
    const DIM: usize = 3;
    fn to_lanes(self) -> [f32; LANES] {
        [self[0], self[1], self[2], 0.0]
    }
    fn from_lanes(l: [f32; LANES]) -> Self {
        [l[0], l[1], l[2]]
    }
}

impl Animatable for [f32; 4] {
    const DIM: usize = 4;
    fn to_lanes(self) -> [f32; LANES] {
        self
    }
    fn from_lanes(l: [f32; LANES]) -> Self {
        l
    }
}

/// Axis-aligned rect in dp (x, y, w, h). gpui-free so core can use it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }
}

impl Animatable for Rect {
    const DIM: usize = 4;
    fn to_lanes(self) -> [f32; LANES] {
        [self.x, self.y, self.w, self.h]
    }
    fn from_lanes(l: [f32; LANES]) -> Self {
        Rect { x: l[0], y: l[1], w: l[2], h: l[3] }
    }
}

#[cfg(feature = "gpui")]
mod gpui_impls {
    use super::*;
    use gpui::{px, Bounds, Corners, Pixels, Point, Size};

    impl Animatable for Point<Pixels> {
        const DIM: usize = 2;
        fn to_lanes(self) -> [f32; LANES] {
            [f32::from(self.x), f32::from(self.y), 0.0, 0.0]
        }
        fn from_lanes(l: [f32; LANES]) -> Self {
            gpui::point(px(l[0]), px(l[1]))
        }
    }
    impl Animatable for Size<Pixels> {
        const DIM: usize = 2;
        fn to_lanes(self) -> [f32; LANES] {
            [f32::from(self.width), f32::from(self.height), 0.0, 0.0]
        }
        fn from_lanes(l: [f32; LANES]) -> Self {
            gpui::size(px(l[0]), px(l[1]))
        }
    }
    impl Animatable for Bounds<Pixels> {
        const DIM: usize = 4;
        fn to_lanes(self) -> [f32; LANES] {
            [f32::from(self.origin.x), f32::from(self.origin.y), f32::from(self.size.width), f32::from(self.size.height)]
        }
        fn from_lanes(l: [f32; LANES]) -> Self {
            Bounds::new(gpui::point(px(l[0]), px(l[1])), gpui::size(px(l[2]), px(l[3])))
        }
    }
    impl Animatable for Corners<Pixels> {
        const DIM: usize = 4;
        fn to_lanes(self) -> [f32; LANES] {
            [f32::from(self.top_left), f32::from(self.top_right), f32::from(self.bottom_right), f32::from(self.bottom_left)]
        }
        fn from_lanes(l: [f32; LANES]) -> Self {
            Corners { top_left: px(l[0]), top_right: px(l[1]), bottom_right: px(l[2]), bottom_left: px(l[3]) }
        }
    }
}
