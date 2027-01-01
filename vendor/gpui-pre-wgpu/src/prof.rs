//! Tang: frame timing, off unless asked for (`set_on`). Logs, every 60 frames,
//! `tag=gpu`: CPU time to build the UI and to record the frame, the wait for a
//! surface texture, and GPU time per kind of pass.
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Instant;

static ON: AtomicBool = AtomicBool::new(false);
static UI_START: Mutex<Option<Instant>> = Mutex::new(None);
pub fn set_on(v: bool) { ON.store(v, Relaxed) }
pub fn on() -> bool { ON.load(Relaxed) }
/// The app starts building this frame's UI.
pub fn ui_start() { if on() { *UI_START.lock().unwrap() = Some(Instant::now()) } }

const MAX: u32 = 64;
#[derive(Default)]
struct Sums { frames: u32, us: BTreeMap<&'static str, f64>, worst: f64, passes: u32 }

pub(crate) struct Prof {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    free: Arc<Mutex<Vec<wgpu::Buffer>>>,
    used: Cell<u32>,
    labels: RefCell<Vec<&'static str>>,
    sums: Arc<Mutex<Sums>>,
    period: f32,
    frames: AtomicU64,
}

impl Prof {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) { return None }
        let size = (MAX * 8) as u64;
        let free = (0..4).map(|_| device.create_buffer(&wgpu::BufferDescriptor { label: Some("prof"), size, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })).collect();
        Some(Prof {
            set: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("prof"), ty: wgpu::QueryType::Timestamp, count: MAX }),
            resolve: device.create_buffer(&wgpu::BufferDescriptor { label: Some("prof"), size, usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false }),
            free: Arc::new(Mutex::new(free)), used: Cell::new(0), labels: Default::default(), sums: Default::default(), period: queue.get_timestamp_period(), frames: AtomicU64::new(0),
        })
    }
    pub(crate) fn start(&self) { self.used.set(0); self.labels.borrow_mut().clear() }
    pub(crate) fn pass(&self, label: &'static str) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let i = self.used.get();
        if i + 2 > MAX { return None }
        self.used.set(i + 2);
        self.labels.borrow_mut().push(label);
        Some(wgpu::RenderPassTimestampWrites { query_set: &self.set, beginning_of_pass_write_index: Some(i), end_of_pass_write_index: Some(i + 1) })
    }
    /// Before the encoder is finished: read this frame's timestamps back later.
    pub(crate) fn end(&self, enc: &mut wgpu::CommandEncoder) -> Option<wgpu::Buffer> {
        let n = self.used.get();
        if n == 0 { return None }
        let b = self.free.lock().unwrap().pop()?;
        enc.resolve_query_set(&self.set, 0..n, &self.resolve, 0);
        enc.copy_buffer_to_buffer(&self.resolve, 0, &b, 0, (n * 8) as u64);
        Some(b)
    }
    pub(crate) fn submitted(&self, device: &wgpu::Device, buf: Option<wgpu::Buffer>, acquire: f64, record: f64, began: Instant) {
        let ui = UI_START.lock().unwrap().take().map_or(0.0, |t| began.duration_since(t).as_secs_f64() * 1e6);
        {
            let mut s = self.sums.lock().unwrap();
            s.frames += 1;
            *s.us.entry("cpu-ui").or_default() += ui;
            *s.us.entry("cpu-record").or_default() += record;
            *s.us.entry("wait-surface").or_default() += acquire;
        }
        if let Some(buf) = buf {
            let (labels, n, period) = (self.labels.borrow().clone(), self.used.get(), self.period);
            let (free, sums, b2) = (self.free.clone(), self.sums.clone(), buf.clone());
            buf.slice(..(n * 8) as u64).map_async(wgpu::MapMode::Read, move |r| {
                if r.is_ok() {
                    let t: Vec<u64> = b2.slice(..(n * 8) as u64).get_mapped_range().chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect();
                    let us = |a: u64, b: u64| b.saturating_sub(a) as f64 * period as f64 / 1e3;
                    let mut s = sums.lock().unwrap();
                    for (i, l) in labels.iter().enumerate() { *s.us.entry(l).or_default() += us(t[2 * i], t[2 * i + 1]) }
                    let all = us(t.iter().step_by(2).copied().min().unwrap_or(0), t.iter().skip(1).step_by(2).copied().max().unwrap_or(0));
                    *s.us.entry("gpu-all").or_default() += all;
                    s.worst = s.worst.max(all);
                    s.passes += labels.len() as u32;
                }
                b2.unmap();
                free.lock().unwrap().push(b2);
            });
        }
        let _ = device.poll(wgpu::PollType::Poll);
        if self.frames.fetch_add(1, Relaxed) % 30 == 29 {
            let s = std::mem::take(&mut *self.sums.lock().unwrap());
            let n = s.frames.max(1) as f64;
            let parts: Vec<String> = s.us.iter().map(|(k, v)| format!("{k}={:.2}", v / n / 1000.0)).collect();
            log::info!("tag=gpu frames={} passes={:.1} gpu-worst={:.2} {}", s.frames, s.passes as f64 / n, s.worst / 1000.0, parts.join(" "));
        }
    }
}
