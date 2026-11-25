//! Release velocity from timestamped touch samples (no heap).

use crate::animatable::LANES;

const KEEP: usize = 4;
/// Samples older than this (relative to the newest) are ignored.
const WINDOW_NS: i64 = 50_000_000;
/// If the newest sample is older than this at release, the finger had stopped.
const STOPPED_NS: i64 = 40_000_000;

#[derive(Clone, Copy, Debug, Default)]
pub struct VelocityTracker {
    s: [(i64, [f32; LANES]); KEEP],
    n: u8,
    head: u8,
}

impl VelocityTracker {
    pub fn clear(&mut self) {
        self.n = 0;
    }

    pub fn push(&mut self, t_ns: i64, x: [f32; LANES]) {
        self.s[self.head as usize] = (t_ns, x);
        self.head = ((self.head as usize + 1) % KEEP) as u8;
        self.n = (self.n + 1).min(KEEP as u8);
    }

    fn nth_newest(&self, i: usize) -> (i64, [f32; LANES]) {
        self.s[(self.head as usize + KEEP - 1 - i) % KEEP]
    }

    /// Least-squares slope (units/s) over the newest ≤ 3 samples within 50 ms.
    /// Zero if there is < 2 samples or the newest is > 40 ms older than `now_ns`.
    pub fn estimate(&self, now_ns: i64) -> [f32; LANES] {
        let mut out = [0.0; LANES];
        if self.n < 2 {
            return out;
        }
        let (t0, _) = self.nth_newest(0);
        if now_ns - t0 > STOPPED_NS {
            return out;
        }
        let mut used = 0usize;
        let (mut st, mut stt) = (0.0f64, 0.0f64);
        let mut sx = [0.0f64; LANES];
        let mut stx = [0.0f64; LANES];
        for i in 0..(self.n as usize).min(3) {
            let (t, x) = self.nth_newest(i);
            if t0 - t > WINDOW_NS {
                break;
            }
            let tt = (t - t0) as f64 * 1e-9;
            st += tt;
            stt += tt * tt;
            for l in 0..LANES {
                sx[l] += x[l] as f64;
                stx[l] += tt * x[l] as f64;
            }
            used += 1;
        }
        if used < 2 {
            return out;
        }
        let n = used as f64;
        let den = n * stt - st * st;
        if den.abs() < 1e-18 {
            return out;
        }
        for l in 0..LANES {
            out[l] = ((n * stx[l] - st * sx[l]) / den) as f32;
        }
        out
    }
}
