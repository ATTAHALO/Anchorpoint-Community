// 三层校验：Fast 结构 / Standard 抽样哈希 / Strict 全量哈希

use anchorpoint_core::models::VerifyLevel;
use anchorpoint_core::{Error, Result};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct VerifyResult {
    pub files: u64,
    pub bytes: u64,
    pub mismatches: Vec<String>,
}

impl VerifyResult {
    pub fn ok(&self) -> bool { self.mismatches.is_empty() }
}

const CHUNK: usize = 4 * 1024 * 1024;
const SAMPLE: u64 = 4 * 1024 * 1024;

/// 校验 src 与 dst 内容一致
pub fn verify(src: &Path, dst: &Path, level: VerifyLevel) -> Result<VerifyResult> {
    let mut r = VerifyResult::default();
    walk(src, src, dst, level, &mut r)?;
    Ok(r)
}

fn walk(root_src: &Path, cur: &Path, dst_root: &Path, level: VerifyLevel, r: &mut VerifyResult) -> Result<()> {
    let rel = cur.strip_prefix(root_src).unwrap_or(Path::new(""));
    let dst_cur = if rel.as_os_str().is_empty() { dst_root.to_path_buf() } else { dst_root.join(rel) };

    if !dst_cur.exists() {
        r.mismatches.push(format!("目标缺失: {}", rel.display()));
        return Ok(());
    }

    let rd = match std::fs::read_dir(cur) {
        Ok(x) => x,
        Err(_) => return Ok(()),
    };

    for item in rd.flatten() {
        let p = item.path();
        let Ok(md) = std::fs::symlink_metadata(&p) else { continue };
        let ft = md.file_type();
        if ft.is_symlink() { continue; }
        if ft.is_dir() {
            walk(root_src, &p, dst_root, level, r)?;
        } else if ft.is_file() {
            let rel_f = p.strip_prefix(root_src).unwrap_or(Path::new(""));
            let d = dst_root.join(rel_f);
            r.files += 1;
            r.bytes += md.len();
            match std::fs::metadata(&d) {
                Ok(dmd) if dmd.len() == md.len() => {}
                Ok(dmd) => {
                    r.mismatches.push(format!("大小不符 {}: {} vs {}", rel_f.display(), md.len(), dmd.len()));
                    continue;
                }
                Err(_) => {
                    r.mismatches.push(format!("目标缺失: {}", rel_f.display()));
                    continue;
                }
            }
            match level {
                VerifyLevel::Fast => {}
                VerifyLevel::Standard => {
                    let pairs = sample_ranges(md.len());
                    for (off, len) in pairs {
                        let a = hash_range(&p, off, len)?;
                        let b = hash_range(&d, off, len)?;
                        if a != b {
                            r.mismatches.push(format!("内容不符 {} @{}", rel_f.display(), off));
                            break;
                        }
                    }
                }
                VerifyLevel::Strict => {
                    let a = hash_range(&p, 0, md.len())?;
                    let b = hash_range(&d, 0, md.len())?;
                    if a != b {
                        r.mismatches.push(format!("内容不符 {}", rel_f.display()));
                    }
                }
            }
        }
    }
    Ok(())
}

/// 抽样区间：小于 8MB 全量；否则首尾各 4MB
fn sample_ranges(size: u64) -> Vec<(u64, u64)> {
    if size <= SAMPLE * 2 {
        vec![(0, size)]
    } else {
        vec![(0, SAMPLE), (size - SAMPLE, SAMPLE)]
    }
}

pub fn hash_range(path: &Path, offset: u64, len: u64) -> Result<[u8; 32]> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    if len == 0 {
        return Ok(hasher.finalize().into());
    }
    f.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; CHUNK];
    let mut remaining = len;
    while remaining > 0 {
        let want = CHUNK.min(remaining as usize);
        let n = f.read(&mut buf[..want])?;
        if n == 0 { break; }
        hasher.update(&buf[..n]);
        remaining -= n as u64;
    }
    let out: [u8; 32] = hasher.finalize().into();
    Ok(out)
}

pub fn hash_file(path: &Path) -> Result<[u8; 32]> {
    let md = std::fs::metadata(path)?;
    hash_range(path, 0, md.len())
}

/// 校验失败时返回错误
pub fn ensure_ok(r: &VerifyResult) -> Result<()> {
    if r.ok() { return Ok(()); }
    let head: Vec<String> = r.mismatches.iter().take(5).cloned().collect();
    Err(Error::VerifyFailed(format!(
        "{} 个文件不一致，示例: {}", r.mismatches.len(), head.join("; ")
    )))
}

/// 比较两棵树的结构（文件数与总字节）
pub fn quick_match(a: &Path, b: &Path) -> bool {
    match (tree_stat(a), tree_stat(b)) {
        (Some(x), Some(y)) => x.0 == y.0 && x.1 == y.1,
        _ => false,
    }
}

fn tree_stat(p: &Path) -> Option<(u64, u64)> {
    let mut files = 0u64;
    let mut bytes = 0u64;
    let mut stack: Vec<PathBuf> = vec![p.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let rd = std::fs::read_dir(&cur).ok()?;
        for it in rd.flatten() {
            let md = std::fs::symlink_metadata(it.path()).ok()?;
            if md.is_dir() { stack.push(it.path()); }
            else if md.is_file() { files += 1; bytes += md.len(); }
        }
    }
    Some((files, bytes))
}
