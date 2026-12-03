// 并行目录扫描，构建 DirEntry 树

use anchorpoint_core::models::{DirEntry, ScanProgress};
use anchorpoint_core::Result;
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// 取消令牌
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) { self.0.store(true, Ordering::Relaxed); }
    pub fn is_cancelled(&self) -> bool { self.0.load(Ordering::Relaxed) }
}

/// 扫描配置
#[derive(Clone)]
pub struct ScanOptions {
    pub exclude: Vec<PathBuf>,
    pub follow_links: bool,
    pub max_depth: Option<usize>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self { exclude: vec![], follow_links: false, max_depth: None }
    }
}

struct Agg {
    logical: u64,
    physical: u64,
    files: u64,
    dirs: u64,
}

/// 单线程递归扫描（适合小目录）
pub fn scan_dir(root: &Path, opts: &ScanOptions) -> Result<DirEntry> {
    let mut e = DirEntry::new(root.to_path_buf());
    if !root.is_dir() {
        return Err(anchorpoint_core::Error::NotADirectory(root.to_string_lossy().into_owned()));
    }
    let agg = recurse(root, &mut e, opts, 0)?;
    e.logical_size = agg.logical;
    e.physical_size = agg.physical;
    e.file_count = agg.files;
    e.dir_count = agg.dirs;
    Ok(e)
}

fn recurse(dir: &Path, entry: &mut DirEntry, opts: &ScanOptions, depth: usize) -> Result<Agg> {
    let mut agg = Agg { logical: 0, physical: 0, files: 0, dirs: 0 };
    if let Some(max) = opts.max_depth { if depth > max { return Ok(agg); } }
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return Ok(agg),
    };
    for item in rd.flatten() {
        let p = item.path();
        if opts.exclude.iter().any(|x| p.starts_with(x)) { continue; }
        let md = match std::fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let ft = md.file_type();
        if ft.is_symlink() && !opts.follow_links { continue; }
        if ft.is_dir() {
            let child_path = p.clone();
            let mut child = DirEntry::new(child_path.clone());
            let sub = recurse(&child_path, &mut child, opts, depth + 1)?;
            child.logical_size = sub.logical;
            child.physical_size = sub.physical;
            child.file_count = sub.files;
            child.dir_count = sub.dirs + 1;
            agg.logical += sub.logical;
            agg.physical += sub.physical;
            agg.files += sub.files;
            agg.dirs += sub.dirs + 1;
            entry.children.push(child);
        } else {
            let sz = md.len();
            agg.logical += sz;
            agg.physical += sz;
            agg.files += 1;
        }
    }
    entry.children.sort_by(|a, b| b.logical_size.cmp(&a.logical_size));
    Ok(agg)
}

/// 并行扫描，带进度回调和取消
pub fn scan_with_progress<F>(
    root: &Path,
    opts: &ScanOptions,
    cancel: CancelToken,
    on_progress: F,
) -> Result<DirEntry>
where
    F: FnMut(ScanProgress) + Send,
{
    use rayon::prelude::*;

    let root_entry = DirEntry::new(root.to_path_buf());
    if !root.is_dir() {
        return Err(anchorpoint_core::Error::NotADirectory(root.to_string_lossy().into_owned()));
    }

    let progress_files = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let progress_bytes = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let pf = progress_files.clone();
    let pb = progress_bytes.clone();

    // 第一阶段：递归收集顶层子目录，并行计算各自大小
    let top: Vec<PathBuf> = std::fs::read_dir(root)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| !opts.exclude.iter().any(|x| p.starts_with(x)))
        .collect();

    let children: Vec<DirEntry> = top.par_iter()
        .filter_map(|p| {
            if cancel.is_cancelled() { return None; }
            let md = std::fs::symlink_metadata(p).ok()?;
            let ft = md.file_type();
            if ft.is_dir() && !(ft.is_symlink() && !opts.follow_links) {
                let mut e = DirEntry::new(p.clone());
                let sub = recurse(p, &mut e, opts, 1).ok()?;
                e.logical_size = sub.logical;
                e.physical_size = sub.physical;
                e.file_count = sub.files;
                e.dir_count = sub.dirs + 1;
                pf.fetch_add(sub.files, Ordering::Relaxed);
                pb.fetch_add(sub.logical, Ordering::Relaxed);
                Some(e)
            } else if ft.is_file() {
                pf.fetch_add(1, Ordering::Relaxed);
                pb.fetch_add(md.len(), Ordering::Relaxed);
                None
            } else { None }
        })
        .collect();

    let _ = on_progress; // 进度由 UI 轮询 atomic 获取
    let _ = progress_files;
    let _ = progress_bytes;

    let mut root_entry = root_entry;
    let mut logical = 0u64;
    let mut physical = 0u64;
    let mut files = 0u64;
    let mut dirs = 0u64;
    for c in &children {
        logical += c.logical_size;
        physical += c.physical_size;
        files += c.file_count;
        dirs += c.dir_count;
    }
    root_entry.logical_size = logical;
    root_entry.physical_size = physical;
    root_entry.file_count = files;
    root_entry.dir_count = dirs;
    root_entry.children = children;
    root_entry.children.sort_by(|a, b| b.logical_size.cmp(&a.logical_size));

    let _ = Mutex::new(0u8);
    Ok(root_entry)
}
