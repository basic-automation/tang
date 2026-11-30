//! On-disk thumbnail cache with a byte cap, evicting least-recently-used files (by mtime).
use std::path::{Path, PathBuf};
use sha2::{Digest, Sha256};

pub const DEFAULT_CAP_BYTES: u64 = 50 * 1024 * 1024;

pub struct ThumbCache { dir: PathBuf, cap: u64 }

impl ThumbCache {
    pub fn new(dir: impl Into<PathBuf>, cap: u64) -> std::io::Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir, cap })
    }
    pub fn path_for(&self, url: &str) -> PathBuf { self.dir.join(format!("{:x}", Sha256::digest(url.as_bytes()))) }

    /// Cached bytes, touching the file so it counts as recently used.
    pub fn get(&self, url: &str) -> Option<Vec<u8>> {
        let p = self.path_for(url);
        let b = std::fs::read(&p).ok()?;
        let _ = std::fs::File::options().append(true).open(&p).and_then(|f| f.set_modified(std::time::SystemTime::now()));
        Some(b)
    }

    pub fn put(&self, url: &str, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::write(self.path_for(url), bytes)?;
        self.evict()
    }

    fn evict(&self) -> std::io::Result<()> {
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = std::fs::read_dir(&self.dir)?
            .flatten()
            .filter_map(|e| { let m = e.metadata().ok()?; Some((m.modified().ok()?, m.len(), e.path())) })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        files.sort_by_key(|f| f.0);
        for (_, len, p) in files { if total <= self.cap { break } let _ = std::fs::remove_file(&p); total -= len; }
        Ok(())
    }
    pub fn dir(&self) -> &Path { &self.dir }
    /// Feed reset "Start over": every cached image deleted; the (empty) dir stays usable.
    pub fn clear(&self) -> std::io::Result<()> {
        if self.dir.exists() { std::fs::remove_dir_all(&self.dir)? }
        std::fs::create_dir_all(&self.dir)
    }
}

/// Thumbnails load only on unmetered networks, or while the −1 page is open.
pub fn may_fetch_thumbs(unmetered: bool, page_open: bool) -> bool { unmetered || page_open }

/// Reader images load by themselves only on unmetered networks; on metered
/// ones each waits for a tap. (Read the network state fresh, not once per article.)
pub fn auto_load_inline(unmetered: bool) -> bool { unmetered }

/// Where a reader image is: drawn, on its way, failed (tap retries), or waiting for a tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImgState { Loaded, Loading, Failed, TapToLoad }

/// `loaded`/`failed`/`asked` describe the URL's fetch; `auto` is `auto_load_inline` now;
/// `tapped` is a tap on this image (or "load images" for the article).
pub fn img_state(loaded: bool, failed: bool, asked: bool, auto: bool, tapped: bool) -> ImgState {
    if loaded { ImgState::Loaded } else if failed { ImgState::Failed } else if asked || auto || tapped { ImgState::Loading } else { ImgState::TapToLoad }
}

/// Largest thumbnail width kept in memory.
pub const MAX_W: u32 = 640;

/// Decode JPEG / PNG / WebP / GIF bytes, shrink to ≤ 640 px wide, return (w, h, BGRA) for GPUI.
pub fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let im = image::load_from_memory(bytes).ok()?;
    let im = if im.width() > MAX_W { im.thumbnail(MAX_W, (MAX_W as u64 * im.height() as u64 / im.width().max(1) as u64) as u32) } else { im };
    let mut buf = im.to_rgba8();
    for p in buf.pixels_mut() { p.0.swap(0, 2) }
    Some((buf.width(), buf.height(), buf.into_raw()))
}

#[cfg(test)]
mod gate_tests {
    use super::*;

    #[test]
    fn metered_gate() {
        assert!(auto_load_inline(true));
        assert!(!auto_load_inline(false));
        assert!(may_fetch_thumbs(false, true) && may_fetch_thumbs(true, false) && !may_fetch_thumbs(false, false));
    }

    #[test]
    fn loading_is_not_tap_to_load() {
        // Unmetered: a fresh image is loading, never a "tap to load" pill.
        assert_eq!(img_state(false, false, false, true, false), ImgState::Loading);
        // Metered: waits for a tap; once tapped it loads.
        assert_eq!(img_state(false, false, false, false, false), ImgState::TapToLoad);
        assert_eq!(img_state(false, false, false, false, true), ImgState::Loading);
        // A failure is its own state on any network, and loaded wins.
        assert_eq!(img_state(false, true, true, true, false), ImgState::Failed);
        assert_eq!(img_state(true, false, true, false, false), ImgState::Loaded);
    }
}
