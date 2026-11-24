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
}

/// Thumbnails load only on unmetered networks, or while the −1 page is open.
pub fn may_fetch_thumbs(unmetered: bool, page_open: bool) -> bool { unmetered || page_open }
