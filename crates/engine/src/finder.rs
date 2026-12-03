// 空间诊断三件套：空目录、重复文件、大文件榜
//
// 行为准则（不可违反）：
//   1. 只读。这三个函数绝不删除、移动、修改任何文件。
//   2. 结果只是"建议"，处置权永远在用户手里。
//   3. 软链接一律跳过，避免环和重复计数。

use crate::scan::CancelToken;
use anchorpoint_core::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 一次遍历同时收集三种结果，避免扫三遍盘
#[derive(Default)]
pub struct WalkResult {
    pub files: Vec<(PathBuf, u64)>,
    pub dirs: Vec<PathBuf>,
    pub truncated: bool,
}

/// 遍历目录。max_files 防止在超大目录上把内存吃光。
pub fn walk(root: &Path, max_files: usize, cancel: &CancelToken) -> WalkResult {
    walk_with_progress(root, max_files, cancel, &mut |_| {})
}

/// 带进度回调的遍历。每 4096 个文件回调一次，供界面显示"已扫 N 个"。
pub fn walk_with_progress(
    root: &Path,
    max_files: usize,
    cancel: &CancelToken,
    on_tick: &mut dyn FnMut(u64),
) -> WalkResult {
    let mut out = WalkResult::default();
    let mut stack = vec![root.to_path_buf()];
    let mut tick: u64 = 0;
    while let Some(dir) = stack.pop() {
        if cancel.is_cancelled() {
            break;
        }
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for item in rd.flatten() {
            let p = item.path();
            let md = match std::fs::symlink_metadata(&p) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let ft = md.file_type();
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                out.dirs.push(p.clone());
                stack.push(p);
            } else if ft.is_file() {
                if out.files.len() >= max_files {
                    out.truncated = true;
                    return out;
                }
                out.files.push((p, md.len()));
                tick += 1;
                if tick % 4096 == 0 {
                    on_tick(tick);
                }
            }
        }
    }
    on_tick(tick);
    out
}

/// 空目录：自身没有文件，且所有后代目录也为空。
/// 返回的是"最外层可整体清掉"的目录，不含其内部已被包含的子目录。
pub fn empty_dirs(root: &Path, cancel: &CancelToken) -> Result<Vec<PathBuf>> {
    let w = walk(root, 5_000_000, cancel);

    // 先按路径深度倒序，从最深的开始判定
    let mut dirs = w.dirs;
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));

    // 有文件的目录直接标记非空
    let mut non_empty: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for (f, _) in &w.files {
        if let Some(parent) = f.parent() {
            non_empty.insert(parent.to_path_buf());
        }
    }

    // 按父目录建索引：否则对每个目录都扫一遍全表，是 O(n²)
    let mut child_map: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for d in &dirs {
        if let Some(p) = d.parent() {
            child_map.entry(p.to_path_buf()).or_default().push(d.clone());
        }
    }

    let mut empties: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for d in &dirs {
        if non_empty.contains(d) {
            continue;
        }
        // 若有任一子目录非空，则本目录也非空
        let has_nonempty_child = child_map
            .get(d)
            .map(|cs| cs.iter().any(|c| !empties.contains(c)))
            .unwrap_or(false);
        if !has_nonempty_child {
            empties.insert(d.clone());
        }
    }

    // 去掉被更上层空目录包含的项：用户要的是"能整体删掉的那一层"
    let mut result: Vec<PathBuf> = empties
        .iter()
        .filter(|d| !d.ancestors().skip(1).any(|a| empties.contains(a) && a != d.as_path()))
        .cloned()
        .collect();
    result.sort();
    Ok(result)
}

/// 一组疑似重复文件
pub struct DupGroup {
    pub size: u64,
    pub files: Vec<PathBuf>,
    /// 除保留一份外可腾出的字节
    pub wasted: u64,
}

/// 重复文件：先按大小分组（大小不同必不重复），
/// 再对同尺寸文件算"首 64KB + 尾 64KB + 长度"的指纹。
/// 不做全文件哈希——那在几十 GB 的模型上要跑几十分钟，而抽样已经能排除绝大多数误判。
pub fn duplicates(root: &Path, min_size: u64, cancel: &CancelToken) -> Result<Vec<DupGroup>> {
    let w = walk(root, 2_000_000, cancel);

    // 第一轮：按大小分桶
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for (p, sz) in w.files {
        if sz < min_size {
            continue;
        }
        by_size.entry(sz).or_default().push(p);
    }

    let mut groups = vec![];
    for (size, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        if cancel.is_cancelled() {
            break;
        }
        // 第二轮：同尺寸内按指纹分组
        let mut by_fp: HashMap<u64, Vec<PathBuf>> = HashMap::new();
        for p in paths {
            match fingerprint(&p, size) {
                Ok(fp) => by_fp.entry(fp).or_default().push(p),
                Err(_) => continue,
            }
        }
        for (_, mut files) in by_fp {
            if files.len() < 2 {
                continue;
            }
            files.sort();
            let wasted = size * (files.len() as u64 - 1);
            groups.push(DupGroup { size, files, wasted });
        }
    }
    groups.sort_by(|a, b| b.wasted.cmp(&a.wasted));
    Ok(groups)
}

/// 首尾各 64KB + 文件长度，组合成 u64。
/// 冲突概率极低；即便碰撞也只是多报一组，不会漏报，更不会误删。
fn fingerprint(path: &Path, size: u64) -> std::io::Result<u64> {
    use std::io::{Read, Seek, SeekFrom};
    const CHUNK: u64 = 64 * 1024;

    let mut f = std::fs::File::open(path)?;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325; // FNV-1a 64 初始值
    let mut mix = |bytes: &[u8]| {
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
    };

    let mut buf = vec![0u8; CHUNK as usize];
    let n = f.read(&mut buf)?;
    mix(&buf[..n]);

    if size > CHUNK * 2 {
        f.seek(SeekFrom::End(-(CHUNK as i64)))?;
        let n = f.read(&mut buf)?;
        mix(&buf[..n]);
    }

    h ^= size;
    Ok(h)
}

/// 大文件榜
pub struct BigFile {
    pub path: PathBuf,
    pub size: u64,
}

pub fn largest(root: &Path, top: usize, cancel: &CancelToken) -> Result<Vec<BigFile>> {
    let w = walk(root, 5_000_000, cancel);
    let mut files = w.files;
    files.sort_by(|a, b| b.1.cmp(&a.1));
    files.truncate(top);
    Ok(files
        .into_iter()
        .map(|(path, size)| BigFile { path, size })
        .collect())
}

/// 按扩展名聚合的占用排行，用于回答"到底什么在吃我的盘"
pub struct TypeBucket {
    pub ext: String,
    pub count: u64,
    pub size: u64,
}

pub fn by_extension(root: &Path, cancel: &CancelToken) -> Result<Vec<TypeBucket>> {
    let w = walk(root, 5_000_000, cancel);
    let mut map: HashMap<String, (u64, u64)> = HashMap::new();
    for (p, sz) in w.files {
        let ext = crate::types::ext_of(&p);
        let e = map.entry(ext).or_insert((0, 0));
        e.0 += 1;
        e.1 += sz;
    }
    let mut v: Vec<TypeBucket> = map
        .into_iter()
        .map(|(ext, (count, size))| TypeBucket { ext, count, size })
        .collect();
    v.sort_by(|a, b| b.size.cmp(&a.size));
    Ok(v)
}

/// 一堆小文件：目录内文件数量多、单个都不大，但合计吃掉大量空间。
/// 典型场景是 node_modules、浏览器缓存、缩略图库——单个文件看着不起眼，
/// 整个目录却能有几个 GB。只看"最大文件榜"永远发现不了它们。
pub struct FilePile {
    pub dir: PathBuf,
    pub file_count: u64,
    pub total_size: u64,
    pub avg_size: u64,
    /// 目录内最大的几个文件，供界面展开预览
    pub sample: Vec<(PathBuf, u64)>,
}

/// 找出小文件堆。
/// - min_files：至少多少个文件才算"一堆"（默认 100）
/// - max_avg：平均文件大小上限（默认 1 MB），超过就不算"小文件"
/// - min_total：总占用下限（默认 100 MB），太小的不值得处理
pub fn file_piles(
    root: &Path,
    min_files: u64,
    max_avg: u64,
    min_total: u64,
    cancel: &CancelToken,
) -> Result<Vec<FilePile>> {
    let w = walk(root, 5_000_000, cancel);

    // 每个目录直接包含的文件数与字节数
    let mut direct: HashMap<PathBuf, (u64, u64)> = HashMap::new();
    let mut samples: HashMap<PathBuf, Vec<(PathBuf, u64)>> = HashMap::new();
    for (p, sz) in &w.files {
        if let Some(parent) = p.parent() {
            let e = direct.entry(parent.to_path_buf()).or_insert((0, 0));
            e.0 += 1;
            e.1 += *sz;
            let s = samples.entry(parent.to_path_buf()).or_default();
            s.push((p.clone(), *sz));
        }
    }

    // 自底向上累加，得到每个目录的"含后代"合计
    let mut dirs: Vec<PathBuf> = w.dirs;
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    let mut agg: HashMap<PathBuf, (u64, u64)> = direct.clone();
    for d in &dirs {
        if let Some(parent) = d.parent() {
            if let Some((c, s)) = agg.get(d).cloned() {
                let e = agg.entry(parent.to_path_buf()).or_insert((0, 0));
                e.0 += c;
                e.1 += s;
            }
        }
    }

    let mut out = vec![];
    for (dir, (count, total)) in agg {
        // 根目录本身不报：它是用户选的扫描范围，报"整个目录是一堆小文件"毫无指导意义
        if dir == root {
            continue;
        }
        if count < min_files || total < min_total {
            continue;
        }
        let avg = total / count.max(1);
        if avg > max_avg {
            continue;
        }
        let mut sample = samples.get(&dir).cloned().unwrap_or_default();
        sample.sort_by(|a, b| b.1.cmp(&a.1));
        sample.truncate(5);
        out.push(FilePile {
            dir,
            file_count: count,
            total_size: total,
            avg_size: avg,
            sample,
        });
    }
    out.sort_by(|a, b| b.total_size.cmp(&a.total_size));
    // 只保留最外层：如果父目录也入选且体积相当，子目录的贡献已被父目录包含
    let mut kept: Vec<FilePile> = vec![];
    for p in out {
        let covered = kept.iter().any(|k| p.dir.starts_with(&k.dir) && k.dir != p.dir);
        if !covered {
            kept.push(p);
        }
    }
    Ok(kept)
}

/// 一次性分析结果。四个视图共用同一次磁盘遍历。
pub struct Findings {
    pub largest: Vec<BigFile>,
    pub piles: Vec<FilePile>,
    pub empties: Vec<PathBuf>,
    pub dups: Vec<DupGroup>,
    pub total_files: u64,
    pub total_size: u64,
}

/// 一次遍历算出全部结论。
///
/// 为什么需要这个：四个独立函数各自 walk 一遍，扫 HOME 这种目录就是四倍开销。
/// 这里只碰一次磁盘，后续全部在内存里算。
pub fn analyze_all(
    root: &Path,
    max_files: usize,
    min_dup_size: u64,
    cancel: &CancelToken,
) -> Findings {
    analyze_all_with_progress(root, max_files, min_dup_size, cancel, &mut |_| {})
}

pub fn analyze_all_with_progress(
    root: &Path,
    max_files: usize,
    min_dup_size: u64,
    cancel: &CancelToken,
    on_tick: &mut dyn FnMut(u64),
) -> Findings {
    let w = walk_with_progress(root, max_files, cancel, on_tick);
    let total_files = w.files.len() as u64;
    let total_size: u64 = w.files.iter().map(|(_, s)| s).sum();

    // ── 大文件榜 ──
    let mut sorted = w.files.clone();
    sorted.sort_by(|a, b| b.1.cmp(&a.1));
    let largest: Vec<BigFile> = sorted
        .iter()
        .take(60)
        .map(|(path, size)| BigFile { path: path.clone(), size: *size })
        .collect();

    // ── 空目录 ──
    let mut dirs = w.dirs.clone();
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    let mut non_empty: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for (f, _) in &w.files {
        if let Some(parent) = f.parent() {
            non_empty.insert(parent.to_path_buf());
        }
    }
    let mut child_map: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for d in &dirs {
        if let Some(p) = d.parent() {
            child_map.entry(p.to_path_buf()).or_default().push(d.clone());
        }
    }
    let mut empties_set: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for d in &dirs {
        if non_empty.contains(d) {
            continue;
        }
        let has_nonempty_child = child_map
            .get(d)
            .map(|cs| cs.iter().any(|c| !empties_set.contains(c)))
            .unwrap_or(false);
        if !has_nonempty_child {
            empties_set.insert(d.clone());
        }
    }
    let mut empties: Vec<PathBuf> = empties_set
        .iter()
        .filter(|d| !d.ancestors().skip(1).any(|a| empties_set.contains(a) && a != d.as_path()))
        .cloned()
        .collect();
    empties.sort();

    // ── 小文件堆 ──
    let mut direct: HashMap<PathBuf, (u64, u64)> = HashMap::new();
    let mut samples: HashMap<PathBuf, Vec<(PathBuf, u64)>> = HashMap::new();
    for (p, sz) in &w.files {
        if let Some(parent) = p.parent() {
            let e = direct.entry(parent.to_path_buf()).or_insert((0, 0));
            e.0 += 1;
            e.1 += *sz;
            samples.entry(parent.to_path_buf()).or_default().push((p.clone(), *sz));
        }
    }
    let mut agg = direct.clone();
    for d in &dirs {
        if let Some(parent) = d.parent() {
            if let Some((c, s)) = agg.get(d).cloned() {
                let e = agg.entry(parent.to_path_buf()).or_insert((0, 0));
                e.0 += c;
                e.1 += s;
            }
        }
    }
    let mut pile_list = vec![];
    for (dir, (count, total)) in &agg {
        if dir.as_path() == root {
            continue;
        }
        if *count < 200 || *total < 200 * 1024 * 1024 {
            continue;
        }
        let avg = *total / (*count).max(1);
        if avg > 2 * 1024 * 1024 {
            continue;
        }
        let mut sample = samples.get(dir).cloned().unwrap_or_default();
        sample.sort_by(|a, b| b.1.cmp(&a.1));
        sample.truncate(5);
        pile_list.push(FilePile {
            dir: dir.clone(),
            file_count: *count,
            total_size: *total,
            avg_size: avg,
            sample,
        });
    }
    pile_list.sort_by(|a, b| b.total_size.cmp(&a.total_size));
    let mut piles: Vec<FilePile> = vec![];
    for p in pile_list {
        if piles.iter().any(|k| p.dir.starts_with(&k.dir) && k.dir != p.dir) {
            continue;
        }
        piles.push(p);
    }

    // ── 重复文件：只对超过门槛的算指纹 ──
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for (p, sz) in &w.files {
        if *sz < min_dup_size {
            continue;
        }
        by_size.entry(*sz).or_default().push(p.clone());
    }
    let mut dups = vec![];
    for (size, paths) in by_size {
        if paths.len() < 2 || cancel.is_cancelled() {
            continue;
        }
        let mut by_fp: HashMap<u64, Vec<PathBuf>> = HashMap::new();
        for p in paths {
            if let Ok(fp) = fingerprint(&p, size) {
                by_fp.entry(fp).or_default().push(p);
            }
        }
        for (_, mut files) in by_fp {
            if files.len() < 2 {
                continue;
            }
            files.sort();
            let wasted = size * (files.len() as u64 - 1);
            dups.push(DupGroup { size, files, wasted });
        }
    }
    dups.sort_by(|a, b| b.wasted.cmp(&a.wasted));

    Findings { largest, piles, empties, dups, total_files, total_size }
}
