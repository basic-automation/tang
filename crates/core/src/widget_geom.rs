//! Pure geometry for native widget frames (WidgetHost.java mirrors it).
//!
//! Rust sends each widget's grid rect once (physical px) and the page motion
//! separately; Java keeps them apart and draws a frame at
//! `screen_rect(rect, dx)`. Neither ever replaces the other.

/// Grid rect in dp → physical px (rounded, not truncated).
pub fn to_px(r: [f32; 4], scale: f32) -> [i32; 4] {
    r.map(|v| (v * scale).round() as i32)
}

/// Page motion as sent: dx quantised to 0.5 px, α to 1 %.
pub fn motion_q(dx_dp: f32, scale: f32, alpha: f32) -> (f32, f32) {
    ((dx_dp * scale * 2.0).round() / 2.0, (alpha.clamp(0.0, 1.0) * 100.0).round() / 100.0)
}

/// Where the frame lands on screen: its grid rect shifted by the page offset.
pub fn screen_rect(r: [i32; 4], dx: f32) -> [f32; 4] {
    [r[0] as f32 + dx, r[1] as f32, r[2] as f32, r[3] as f32]
}

/// Widgets take touches only at rest (no page offset, fully shown).
pub fn takes_touches(q: (f32, f32)) -> bool {
    q.0.abs() < 0.5 && q.1 >= 0.99
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALE: f32 = 2.75;

    #[test]
    fn at_rest_frame_sits_in_its_cell() {
        // A widget in column 2 (x0 = 16 + 2 * 90 dp).
        let px = to_px([196.0, 300.0, 180.0, 90.0], SCALE);
        let q = motion_q(0.0, SCALE, 1.0);
        assert_eq!(screen_rect(px, q.0), [539.0, 825.0, 495.0, 248.0]);
        assert!(takes_touches(q));
    }

    #[test]
    fn page_offset_adds_to_grid_x_never_replaces_it() {
        let px = to_px([196.0, 300.0, 180.0, 90.0], SCALE);
        for dx_dp in [-411.0, -200.25, -0.1, 37.0, 411.0] {
            let q = motion_q(dx_dp, SCALE, 1.0);
            let r = screen_rect(px, q.0);
            assert_eq!(r[0], px[0] as f32 + q.0, "x follows the page by exactly dx");
            assert_eq!(r[1], px[1] as f32, "y never moves with the pager");
        }
    }

    #[test]
    fn same_shift_as_grid_icons() {
        // Icons draw at cell_x + off; the frame must land on the same px.
        let (cell_x, off) = (106.0_f32, -123.4_f32);
        let px = to_px([cell_x, 0.0, 10.0, 10.0], SCALE);
        let q = motion_q(off, SCALE, 1.0);
        let icon_px = (cell_x + off) * SCALE;
        assert!((screen_rect(px, q.0)[0] - icon_px).abs() <= 1.0);
    }

    #[test]
    fn mid_swipe_and_faded_frames_refuse_touches() {
        assert!(!takes_touches(motion_q(-0.5, SCALE, 1.0)));
        assert!(!takes_touches(motion_q(0.0, SCALE, 0.5)));
        assert!(takes_touches(motion_q(0.05, SCALE, 0.996)));
    }

    #[test]
    fn rounding_not_truncation() {
        assert_eq!(to_px([10.9, 0.0, 0.0, 0.0], 1.0)[0], 11);
    }

    #[test]
    fn quantisation_coalesces_subpixel_changes() {
        assert_eq!(motion_q(10.0, SCALE, 1.0), motion_q(10.05, SCALE, 1.0));
        assert_ne!(motion_q(10.0, SCALE, 1.0), motion_q(10.3, SCALE, 1.0));
        assert_eq!(motion_q(0.0, SCALE, 1.4), (0.0, 1.0));
    }
}
