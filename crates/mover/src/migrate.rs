// 迁移主流程：预检 → 复制 → 校验 → 写清单 → 删源 → 建链 → 健康检查 → 记录
// 顺序不可调换：删源必须在校验通过且清单落盘之后

use crate::manifest;
use crate::verify::{self, ensure_ok};
use anchorpoint_core::history::History;
use anchorpoint_core::models::{
    LinkKind, LinkRecord, MigrateProgress, MigrateRequest, MigrateState, VerifyLevel,
};
use anchorpoint_core::{Error, Result};
use anchorpoint_engine::scan::CancelToken;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct MigrateOutcome {
    pub bytes: u64,
    pub files: u64,
    pub elapsed_ms: u128,
    pub link_created: bool,
    pub dry_run: bool,
}

pub struct Migrator {
    history: History,
    cancel: CancelToken,
}

impl Migrator {
    pub fn new(history: History, cancel: CancelToken) -> Self {
        Self { history, cancel }
    }

    pub fn run<F>(&self, req: &MigrateRequest, mut on_progress: F) -> Result<MigrateOutcome>
    where
        F: FnMut(MigrateProgress),
    {
        let t0 = Instant::now();

        // ── 步骤 1：预检 ─────────────────────────────
        precheck(req)?;

        let (files_total, bytes_total) = tree_stat(&req.source)?;
        let mut p = MigrateProgress {
            state: MigrateState::Copying,
            bytes_copied: 0,
            bytes_total,
            files_copied: 0,
            files_total,
        };
        on_progress(p);

        if req.dry_run {
            p.state = MigrateState::Done;
            return Ok(MigrateOutcome {
                bytes: bytes_total,
                files: files_total,
                elapsed_ms: t0.elapsed().as_millis(),
                link_created: false,
                dry_run: true,
            });
        }

        // ── 步骤 2：复制 ─────────────────────────────
        if req.target.exists() {
            let empty = std::fs::read_dir(&req.target)
                .map(|mut d| d.next().is_none())
                .unwrap_or(false);
            if !empty {
                return Err(Error::Other(format!(
                    "目标目录已存在且非空：{}",
                    req.target.display()
                )));
            }
        }
        std::fs::create_dir_all(&req.target)?;

        let mut copied = 0u64;
        let mut copied_files = 0u64;
        copy_tree(&req.source, &req.source, &req.target, &self.cancel, &mut |n| {
            copied += n;
            copied_files += 1;
            p.bytes_copied = copied;
            p.files_copied = copied_files;
            on_progress(p);
        })?;

        if self.cancel.is_cancelled() {
            let _ = std::fs::remove_dir_all(&req.target);
            return Err(Error::Cancelled);
        }

        // ── 步骤 3：校验 ─────────────────────────────
        p.state = MigrateState::Verifying;
        on_progress(p);
        let vr = verify::verify(&req.source, &req.target, req.verify)?;
        ensure_ok(&vr)?;

        // ── 步骤 4：写清单（必须 fsync）───────────────
        let mf = manifest::build(&req.source, &req.target, req.kind)?;
        manifest::write(&mf, &req.target)?;

        // ── 步骤 5：删源 ─────────────────────────────
        p.state = MigrateState::Linking;
        on_progress(p);
        std::fs::remove_dir_all(&req.source)?;

        // ── 步骤 6：建链 ─────────────────────────────
        if let Err(e) = anchorpoint_platform::create_link(&req.source, &req.target, req.kind) {
            // 建链失败：立即把数据搬回去，恢复原状
            let restore = (|| -> Result<()> {
                std::fs::create_dir_all(&req.source)?;
                copy_tree(&req.target, &req.target, &req.source, &self.cancel, &mut |_| {})
            })();
            return Err(Error::Other(format!(
                "建链失败（已尝试恢复原目录：{}）：{e}",
                if restore.is_ok() { "成功" } else { "失败，请手动从目标目录复制回来" }
            )));
        }

        // ── 步骤 7：健康检查 ─────────────────────────
        #[cfg(windows)]
        {
            let healthy = anchorpoint_platform::check_link_health(&req.source).unwrap_or(false);
            if !healthy {
                let _ = anchorpoint_platform::remove_link(&req.source);
                let _ = std::fs::create_dir_all(&req.source);
                let _ = copy_tree(&req.target, &req.target, &req.source, &self.cancel, &mut |_| {});
                let _ = self.history.log_migration(
                    &req.source, &req.target, req.kind, "failed", bytes_total,
                    Some("链接健康检查未通过，已恢复原目录"),
                );
                return Err(Error::Other("链接健康检查未通过，已恢复原目录".into()));
            }
        }

        // ── 步骤 8：记录 ─────────────────────────────
        let rec = LinkRecord {
            id: 0,
            original: req.source.clone(),
            target: req.target.clone(),
            kind: req.kind,
            created_at: anchorpoint_core::history::now_rfc3339(),
            size_bytes: bytes_total,
            healthy: true,
        };
        self.history.add_link(&rec, Some(&mf))?;
        self.history.log_migration(
            &req.source, &req.target, req.kind, "done", bytes_total, None,
        )?;

        p.state = MigrateState::Done;
        p.bytes_copied = bytes_total;
        p.files_copied = files_total;
        on_progress(p);

        Ok(MigrateOutcome {
            bytes: bytes_total,
            files: files_total,
            elapsed_ms: t0.elapsed().as_millis(),
            link_created: true,
            dry_run: false,
        })
    }
}

/// 预检：不通过就不动任何文件
pub fn precheck(req: &MigrateRequest) -> Result<()> {
    let s = &req.source;
    if !s.exists() {
        return Err(Error::PathNotFound(s.to_string_lossy().into_owned()));
    }
    if !s.is_dir() {
        return Err(Error::NotADirectory(s.to_string_lossy().into_owned()));
    }
    if anchorpoint_platform::is_link(s) {
        return Err(Error::SourceIsLink);
    }
    let s_abs = s.canonicalize().unwrap_or_else(|_| s.clone());
    let t_abs = req.target.canonicalize().unwrap_or_else(|_| req.target.clone());
    if t_abs.starts_with(&s_abs) || s_abs.starts_with(&t_abs) {
        return Err(Error::TargetInsideSource);
    }
    if req.kind == LinkKind::Symlink && !anchorpoint_platform::has_symlink_privilege() {
        return Err(Error::NeedSymlinkPrivilege);
    }

    #[cfg(windows)]
    {
        let (_, need) = tree_stat(s)?;
        let free = anchorpoint_platform::free_space(&req.target)
            .or_else(|_| anchorpoint_platform::free_space(&req.target.parent().unwrap_or(Path::new("C:\\"))))
            .unwrap_or(u64::MAX);
        let need_with_margin = need + need / 20;
        if free < need_with_margin {
            return Err(Error::InsufficientSpace { needed: need_with_margin, available: free });
        }
    }
    Ok(())
}

/// 递归复制，保留 mtime，回调增量字节
fn copy_tree<F>(
    root: &Path,
    cur: &Path,
    dst_root: &Path,
    cancel: &CancelToken,
    on_bytes: &mut F,
) -> Result<()>
where
    F: FnMut(u64),
{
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
        let ft = md.file_type();
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            copy_tree(root, &p, dst_root, cancel, on_bytes)?;
        } else if ft.is_file() {
            let rel_f = p.strip_prefix(root).unwrap_or(Path::new(""));
            let d = dst_root.join(rel_f);
            copy_file(&p, &d, md.len(), on_bytes)?;
        }
    }
    Ok(())
}

fn copy_file<F>(src: &Path, dst: &Path, size: u64, on_bytes: &mut F) -> Result<()>
where
    F: FnMut(u64),
{
    use std::fs::File;
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut fin = File::open(src)?;
    let mut fout = File::create(dst)?;
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    loop {
        let n = fin.read(&mut buf)?;
        if n == 0 {
            break;
        }
        fout.write_all(&buf[..n])?;
        on_bytes(n as u64);
    }
    fout.flush()?;

    // 保留修改时间
    if let Ok(mtime) = std::fs::metadata(src).and_then(|m| m.modified()) {
        let times = std::fs::FileTimes::new().set_modified(mtime);
        let _ = std::fs::OpenOptions::new().write(true).open(dst)
            .and_then(|f| f.set_times(times));
    }
    let _ = size;
    Ok(())
}

/// 统计目录：文件数、总字节
pub fn tree_stat(root: &Path) -> Result<(u64, u64)> {
    let mut files = 0u64;
    let mut bytes = 0u64;
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&cur) else { continue };
        for it in rd.flatten() {
            let Ok(md) = std::fs::symlink_metadata(it.path()) else { continue };
            if md.file_type().is_symlink() {
                continue;
            }
            if md.is_dir() {
                stack.push(it.path());
            } else if md.is_file() {
                files += 1;
                bytes += md.len();
            }
        }
    }
    Ok((files, bytes))
}
