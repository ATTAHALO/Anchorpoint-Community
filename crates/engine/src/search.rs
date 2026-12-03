// 文件名索引：内存索引 + 简单通配匹配
// MFT / USN 直读在 v1 作为可选增强，这里先提供遍历版

use anchorpoint_core::models::SearchHit;
use parking_lot::RwLock;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct SearchQuery {
    pub pattern: String,
    pub ext: Option<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub dirs_only: bool,
}

struct Entry {
    path: PathBuf,
    size: u64,
    mtime: u64,
    is_dir: bool,
    name_lower: String,
}

pub struct FileIndex {
    entries: Arc<RwLock<Vec<Entry>>>,
}

impl Default for FileIndex {
    fn default() -> Self { Self { entries: Arc::new(RwLock::new(vec![])) } }
}

impl FileIndex {
    pub fn new() -> Self { Self::default() }

    /// 从一个根目录建立索引（遍历版，不读 MFT）
    pub fn build(&self, root: &Path, cancel: &crate::scan::CancelToken) -> usize {
        let mut vec = Vec::new();
        Self::walk(root, &mut vec, cancel);
        *self.entries.write() = vec;
        self.entries.read().len()
    }

    fn walk(dir: &Path, out: &mut Vec<Entry>, cancel: &crate::scan::CancelToken) {
        if cancel.is_cancelled() { return; }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for item in rd.flatten() {
            if cancel.is_cancelled() { return; }
            let p = item.path();
            let Ok(md) = item.metadata() else { continue };
            let name = item.file_name().to_string_lossy().into_owned();
            let mtime = md.modified().ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs()).unwrap_or(0);
            out.push(Entry {
                path: p.clone(),
                size: if md.is_dir() { 0 } else { md.len() },
                mtime,
                is_dir: md.is_dir(),
                name_lower: name.to_lowercase(),
            });
            if md.is_dir() && !is_reparse(&md) {
                Self::walk(&p, out, cancel);
            }
        }
    }

    pub fn len(&self) -> usize { self.entries.read().len() }
    pub fn is_empty(&self) -> bool { self.entries.read().is_empty() }

    pub fn clear(&self) { self.entries.write().clear(); }

    /// 搜索，限制返回数量
    pub fn search(&self, q: &SearchQuery, limit: usize) -> Vec<SearchHit> {
        let pat = q.pattern.to_lowercase();
        let pat = pat.strip_prefix('*').unwrap_or(&pat).to_string();
        let pat = pat.strip_suffix('*').unwrap_or(&pat).to_string();
        let ext = q.ext.as_ref().map(|e| e.to_lowercase());
        let entries = self.entries.read();
        let mut hits: Vec<SearchHit> = entries.iter()
            .filter(|e| {
                if q.dirs_only && !e.is_dir { return false; }
                if let Some(ext) = &ext {
                    if e.is_dir || !e.name_lower.ends_with(&format!(".{ext}")) { return false; }
                }
                if let Some(mn) = q.min_size { if e.size < mn { return false; } }
                if let Some(mx) = q.max_size { if e.size > mx { return false; } }
                if !pat.is_empty() && !e.name_lower.contains(&pat) { return false; }
                true
            })
            .take(limit)
            .map(|e| SearchHit { path: e.path.clone(), size: e.size, mtime: e.mtime, is_dir: e.is_dir })
            .collect();
        hits.sort_by(|a, b| b.size.cmp(&a.size));
        hits
    }
}

#[cfg(windows)]
fn is_reparse(md: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    md.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn is_reparse(_md: &std::fs::Metadata) -> bool { false }
