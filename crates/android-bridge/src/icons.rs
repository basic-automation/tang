//! Icon loading on one dedicated, permanently attached `icons` thread.
//! Disk cache: `cache/icons/{hash}.bgra` = 16-byte header (w, h, version, 0)
//! + straight-alpha BGRA, which is what GPUI's `RenderImage` wants.

#[cfg(target_os = "android")]
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashSet, VecDeque};
#[cfg(target_os = "android")]
use std::hash::{Hash, Hasher};
#[cfg(target_os = "android")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

use async_channel::{Receiver, Sender};
#[cfg(target_os = "android")]
use jni::objects::JValue;
use tang_core::AppId;

use crate::RawApp;

#[cfg(target_os = "android")]
const VERSION: u32 = 4; // 4: material shapes (bevel/notch/scoop/leaf), rounded 0.30

/// Icon shape (see `LauncherBridge.setIconShape`); part of the cache key.
pub static SHAPE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Hash of the icon style and its tint colours (Phase 6); part of the cache key.
pub static STYLE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconKey {
    pub id: AppId,
    pub serial: u64,
    pub pkg: String,
    pub cls: String,
    pub updated_ms: i64,
    /// Profile flags: a quiet (paused) work profile draws a grey badged icon.
    pub flags: u32,
    pub px: u32,
    /// Mask other than the Icon shape setting (Edit workspaces cards show
    /// each workspace's own shape). `None` = the setting.
    pub shape: Option<u8>,
}

/// What an icon was rendered from; a change means the cached image is stale.
pub type IconStamp = (i64, u32);

impl IconKey {
    pub fn new(app: &RawApp, px: u32) -> Self {
        Self { id: app.id(), serial: app.serial, pkg: app.pkg.clone(), cls: app.cls.clone(), updated_ms: app.updated_ms, flags: app.flags, px, shape: None }
    }
    /// The same icon masked with `shape` instead of the setting.
    pub fn with_shape(mut self, shape: u8) -> Self {
        self.shape = Some(shape);
        self
    }
    fn shape_index(&self) -> u32 {
        self.shape.map_or_else(|| SHAPE.load(std::sync::atomic::Ordering::Relaxed), u32::from)
    }
    pub fn stamp(&self) -> IconStamp {
        (self.updated_ms, self.flags)
    }
    #[cfg(target_os = "android")]
    fn file(&self, dir: &Path) -> PathBuf {
        let mut h = DefaultHasher::new();
        (self.serial, &self.pkg, &self.cls, self.updated_ms, self.flags, self.px, VERSION, self.shape_index(), STYLE.load(std::sync::atomic::Ordering::Relaxed)).hash(&mut h);
        dir.join(format!("{:016x}.bgra", h.finish()))
    }
}

#[derive(Clone)]
pub struct IconRgba {
    pub w: u32,
    pub h: u32,
    /// Straight-alpha BGRA.
    pub bgra: Vec<u8>,
    /// Stamp of the key it was rendered for.
    pub stamp: IconStamp,
    /// `IconKey::shape` it was rendered for.
    pub shape: Option<u8>,
}

struct Queue {
    jobs: Mutex<(VecDeque<IconKey>, HashSet<IconKey>)>,
    cv: Condvar,
}

#[derive(Clone)]
pub struct Handle(Arc<Queue>);

impl Handle {
    /// Queue keys; `front` for visible rows, back for prefetch. Duplicates
    /// already queued are moved, not repeated.
    pub fn request(&self, keys: impl IntoIterator<Item = IconKey>, front: bool) {
        let mut g = self.0.jobs.lock().unwrap();
        let keys: Vec<IconKey> = keys.into_iter().collect();
        let iter: Box<dyn Iterator<Item = IconKey>> = if front { Box::new(keys.into_iter().rev()) } else { Box::new(keys.into_iter()) };
        for k in iter {
            if g.1.contains(&k) {
                if !front {
                    continue;
                }
                g.0.retain(|q| q != &k);
            } else {
                g.1.insert(k.clone());
            }
            if front { g.0.push_front(k) } else { g.0.push_back(k) }
        }
        self.0.cv.notify_one();
    }
}

pub struct IconWorker;

impl IconWorker {
    pub fn spawn(cache_dir: PathBuf) -> (Handle, Receiver<(AppId, IconRgba)>) {
        let q = Arc::new(Queue { jobs: Mutex::new((VecDeque::new(), HashSet::new())), cv: Condvar::new() });
        let (tx, rx) = async_channel::unbounded();
        let dir = cache_dir.join("icons");
        let _ = std::fs::create_dir_all(&dir);
        let qq = q.clone();
        std::thread::Builder::new()
            .name("icons".into())
            .spawn(move || run(qq, dir, tx))
            .expect("spawn icons");
        (Handle(q), rx)
    }
}

#[cfg(target_os = "android")]
fn run(q: Arc<Queue>, dir: PathBuf, tx: Sender<(AppId, IconRgba)>) {
    // One attach for the thread's whole life.
    let r = gpui_mobile::android::jni::with_env(|env| {
        let mut buf: Vec<u8> = Vec::new();
        loop {
            let key = {
                let mut g = q.jobs.lock().unwrap();
                loop {
                    if let Some(k) = g.0.pop_front() {
                        g.1.remove(&k);
                        break k;
                    }
                    g = q.cv.wait(g).unwrap();
                }
            };
            let file = key.file(&dir);
            let icon = match read_cached(&file) {
                Some(i) => Some(i),
                None => match render(env, &key, &mut buf) {
                    Ok(true) => {
                        rgba_premul_to_bgra(&mut buf);
                        let icon = IconRgba { w: key.px, h: key.px, bgra: buf.clone(), stamp: key.stamp(), shape: None };
                        write_cached(&file, &icon);
                        Some(icon)
                    }
                    Ok(false) => None,
                    Err(e) => {
                        log::warn!("icon {}: {e}", key.pkg);
                        None
                    }
                },
            };
            if let Some(mut icon) = icon {
                icon.stamp = key.stamp();
                icon.shape = key.shape;
                if tx.send_blocking((key.id, icon)).is_err() {
                    return Ok(());
                }
            }
        }
    });
    if let Err(e) = r {
        log::error!("icons thread: {e}");
    }
}

#[cfg(target_os = "android")]
fn render(env: &mut jni::Env, key: &IconKey, buf: &mut Vec<u8>) -> Result<bool, String> {
    let Some(cls) = crate::refs::BRIDGE_CLASS.get() else { return Err("no bridge class".into()) };
    let len = (key.px * key.px * 4) as usize;
    buf.clear();
    buf.resize(len, 0);
    env.with_local_frame(8, |env| -> Result<bool, jni::errors::Error> {
        let p = env.new_string(&key.pkg)?;
        let c = env.new_string(&key.cls)?;
        // SAFETY: `buf` outlives the call and is not touched until it returns;
        // the ByteBuffer is a local ref dropped with this frame.
        let bb = unsafe { env.new_direct_byte_buffer(buf.as_mut_ptr(), len)? };
        let r = env.call_static_method(
            cls,
            jni::jni_str!("iconIntoShaped"),
            jni::jni_sig!("(JLjava/lang/String;Ljava/lang/String;IILjava/nio/ByteBuffer;)Z"),
            &[JValue::Long(key.serial as i64), JValue::Object(&p), JValue::Object(&c), JValue::Int(key.px as i32), JValue::Int(key.shape_index() as i32), JValue::Object(&bb)],
        );
        if env.exception_check() {
            env.exception_describe();
            env.exception_clear();
            return Ok(false);
        }
        r?.z()
    })
    .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
fn run(q: Arc<Queue>, _dir: PathBuf, tx: Sender<(AppId, IconRgba)>) {
    loop {
        let key = {
            let mut g = q.jobs.lock().unwrap();
            loop {
                if let Some(k) = g.0.pop_front() {
                    g.1.remove(&k);
                    break k;
                }
                g = q.cv.wait(g).unwrap();
            }
        };
        let mut icon = crate::host::icon_shaped(&key.pkg, key.px, key.shape_index() as u8);
        icon.stamp = key.stamp();
        icon.shape = key.shape;
        if tx.send_blocking((key.id, icon)).is_err() {
            return;
        }
    }
}

/// Host: a placeholder icon (see [`crate::host::icon`]).
#[cfg(not(target_os = "android"))]
pub fn synth(key: &str, px: u32) -> IconRgba {
    crate::host::icon(key, px)
}

/// Android bitmaps are premultiplied RGBA; GPUI wants straight BGRA.
pub fn rgba_premul_to_bgra(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

#[cfg(target_os = "android")]
fn read_cached(file: &Path) -> Option<IconRgba> {
    let data = std::fs::read(file).ok()?;
    if data.len() < 16 {
        return None;
    }
    let w = u32::from_le_bytes(data[0..4].try_into().ok()?);
    let h = u32::from_le_bytes(data[4..8].try_into().ok()?);
    let v = u32::from_le_bytes(data[8..12].try_into().ok()?);
    if v != VERSION || data.len() != 16 + (w * h * 4) as usize {
        return None;
    }
    Some(IconRgba { w, h, bgra: data[16..].to_vec(), stamp: (0, 0), shape: None })
}

#[cfg(target_os = "android")]
fn write_cached(file: &Path, icon: &IconRgba) {
    let mut out = Vec::with_capacity(16 + icon.bgra.len());
    for v in [icon.w, icon.h, VERSION, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&icon.bgra);
    let tmp = file.with_extension("tmp");
    if std::fs::write(&tmp, &out).and_then(|_| std::fs::rename(&tmp, file)).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}
