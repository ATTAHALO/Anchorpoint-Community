// 扫描结果磁盘缓存：二次打开秒开

use anchorpoint_core::models::DirEntry;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub struct IndexCache {
    dir: PathBuf,
    max_age: Duration,
}

impl IndexCache {
    pub fn new(cache_dir: PathBuf, max_age_hours: u32) -> Self {
        Self { dir: cache_dir, max_age: Duration::from_secs(max_age_hours as u64 * 3600) }
    }

    pub fn open_default() -> Self {
        Self::new(anchorpoint_core::Config::dir().join("cache"), 12)
    }

    fn key_for(root: &Path) -> String {
        let s = root.to_string_lossy();
        let mut h: u64 = 1469598103934665603;
        for b in s.bytes() { h ^= b as u64; h = h.wrapping_mul(1099511628211); }
        format!("{h:016x}")
    }

    fn path_for(&self, root: &Path) -> PathBuf {
        self.dir.join(format!("{}.json", Self::key_for(root)))
    }

    pub fn load(&self, root: &Path) -> Option<DirEntry> {
        let p = self.path_for(root);
        let md = std::fs::metadata(&p).ok()?;
        let age = SystemTime::now().duration_since(md.modified().ok()?).ok()?;
        if age > self.max_age { return None; }
        let s = std::fs::read_to_string(p).ok()?;
        serde_json::from_str(&s).ok()
    }

    pub fn store(&self, root: &Path, entry: &DirEntry) -> anchorpoint_core::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let s = serde_json::to_string(entry).map_err(|e| anchorpoint_core::Error::Other(e.to_string()))?;
        std::fs::write(self.path_for(root), s)?;
        Ok(())
    }

    pub fn clear(&self) -> usize {
        let mut n = 0;
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for f in rd.flatten() {
                if f.path().extension().map(|e| e == "json").unwrap_or(false) {
                    if std::fs::remove_file(f.path()).is_ok() { n += 1; }
                }
            }
        }
        n
    }

    pub fn cache_size(&self) -> u64 {
        let mut s = 0;
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for f in rd.flatten() {
                s += f.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
        s
    }
}
