// 快照差分：让用户"开始观察 → 用一会儿程序 → 结束观察"，
// 找出观察期间增长最快的目录，即为该程序真实的缓存位置

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub at: u64,
    pub entries: HashMap<PathBuf, u64>,
}

#[derive(Debug, Clone)]
pub struct GrowthItem {
    pub path: PathBuf,
    pub before: u64,
    pub after: u64,
    pub delta: u64,
}

impl GrowthItem {
    pub fn delta_human(&self) -> String {
        anchorpoint_engine::types::human_size(self.delta)
    }
}

/// 采集快照：只记录目录大小，不读文件内容
pub fn take_snapshot(root: &Path, max_depth: usize) -> Snapshot {
    let mut entries = HashMap::new();
    walk(root, root, 0, max_depth, &mut entries);
    Snapshot {
        at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        entries,
    }
}

fn walk(root: &Path, cur: &Path, depth: usize, max_depth: usize, out: &mut HashMap<PathBuf, u64>) {
    if depth > max_depth { return; }
    let Ok(rd) = std::fs::read_dir(cur) else { return };
    let mut dir_size = 0u64;
    let mut subdirs = Vec::new();
    for it in rd.flatten() {
        let Ok(md) = std::fs::symlink_metadata(it.path()) else { continue };
        if md.file_type().is_symlink() { continue; }
        if md.is_dir() {
            subdirs.push(it.path());
        } else if md.is_file() {
            dir_size += md.len();
        }
    }
    let key = cur.strip_prefix(root).map(|p| p.to_path_buf()).unwrap_or_else(|_| cur.to_path_buf());
    out.insert(key, dir_size);
    for d in subdirs {
        walk(root, &d, depth + 1, max_depth, out);
    }
}

/// 对比两个快照，返回增长项（按增量倒序）
pub fn diff_snapshots(before: &Snapshot, after: &Snapshot, min_delta: u64) -> Vec<GrowthItem> {
    let mut out = Vec::new();
    for (path, &a) in &after.entries {
        let b = before.entries.get(path).copied().unwrap_or(0);
        if a > b && a - b >= min_delta {
            out.push(GrowthItem { path: path.clone(), before: b, after: a, delta: a - b });
        }
    }
    out.sort_by(|x, y| y.delta.cmp(&x.delta));
    out
}

/// 把增长项聚合成顶层目录（避免刷屏）
pub fn aggregate_top(mut items: Vec<GrowthItem>, top_n: usize) -> Vec<GrowthItem> {
    items.sort_by(|a, b| b.delta.cmp(&a.delta));
    items.truncate(top_n);
    items
}
