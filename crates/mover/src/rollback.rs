// 回滚：删链接 → 数据搬回源 → 校验 →（可选）删目标

use crate::verify::{self, ensure_ok};
use anchorpoint_core::history::History;
use anchorpoint_core::models::Manifest;
use anchorpoint_core::{Error, Result};
use anchorpoint_engine::scan::CancelToken;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RollbackMode {
    /// 数据搬回源位置，保留目标目录副本
    KeepCopy,
    /// 数据搬回源位置，并删除目标目录
    MoveBack,
    /// 只删链接，不动任何数据（用户只想恢复原目录结构时使用）
    UnlinkOnly,
}

/// 执行回滚
pub fn rollback(
    link_path: &Path,
    manifest: &Manifest,
    history: &History,
    link_id: i64,
    mode: RollbackMode,
    cancel: &CancelToken,
) -> Result<()> {
    let target = &manifest.target;

    if mode == RollbackMode::UnlinkOnly {
        anchorpoint_platform::remove_link(link_path)?;
        history.remove_link(link_id)?;
        return Ok(());
    }

    if !target.exists() {
        return Err(Error::PathNotFound(target.to_string_lossy().into_owned()));
    }

    // 源盘必须有足够空间
    #[cfg(windows)]
    {
        let need: u64 = manifest.items.iter().map(|i| i.size).sum();
        let free = anchorpoint_platform::free_space(link_path.parent().unwrap_or(Path::new("C:\\")))
            .unwrap_or(u64::MAX);
        if free < need + need / 20 {
            return Err(Error::InsufficientSpace { needed: need + need / 20, available: free });
        }
    }

    // 1. 如果源位置是链接，先删链接（只删链接，不碰数据）
    if anchorpoint_platform::is_link(link_path) {
        anchorpoint_platform::remove_link(link_path)?;
    }
    // 2. 建源目录
    std::fs::create_dir_all(link_path)?;

    // 3. 数据搬回
    copy_back(target, target, link_path, cancel)?;

    // 4. 校验
    let vr = verify::verify(target, link_path, anchorpoint_core::models::VerifyLevel::Standard)?;
    ensure_ok(&vr)?;
    history.remove_link(link_id)?;

    // 5. 删目标（仅 MoveBack）
    if mode == RollbackMode::MoveBack {
        std::fs::remove_dir_all(target)?;
    }
    Ok(())
}

fn copy_back(
    root: &Path,
    cur: &Path,
    dst_root: &Path,
    cancel: &CancelToken,
) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let rel = cur.strip_prefix(root).unwrap_or(Path::new(""));
    let dst_cur = if rel.as_os_str().is_empty() {
        dst_root.to_path_buf()
    } else {
        dst_root.join(rel)
    };
    std::fs::create_dir_all(&dst_cur)?;

    let rd = std::fs::read_dir(cur)?;
    for item in rd.flatten() {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let p = item.path();
        let md = std::fs::symlink_metadata(&p)?;
        if md.file_type().is_symlink() {
            continue;
        }
        if md.is_dir() {
            copy_back(root, &p, dst_root, cancel)?;
        } else if md.is_file() {
            let rel_f = p.strip_prefix(root).unwrap_or(Path::new(""));
            let d = dst_root.join(rel_f);
            if let Some(parent) = d.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&p, &d)?;
        }
    }
    Ok(())
}
