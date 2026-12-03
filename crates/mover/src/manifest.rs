// 回滚清单：落盘并 fsync，只有落盘成功才允许删源

use anchorpoint_core::models::{LinkKind, Manifest, ManifestItem};
use anchorpoint_core::{Error, Result};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = ".anchorpoint-manifest.json";

/// 生成清单（不写盘）
pub fn build(src: &Path, dst: &Path, kind: LinkKind) -> Result<Manifest> {
    let mut items = Vec::new();
    collect(src, src, &mut items)?;
    Ok(Manifest {
        version: 1,
        created_at: anchorpoint_core::history::now_rfc3339(),
        source: src.to_path_buf(),
        target: dst.to_path_buf(),
        link_kind: kind,
        items,
    })
}

fn collect(root: &Path, cur: &Path, out: &mut Vec<ManifestItem>) -> Result<()> {
    let rd = match std::fs::read_dir(cur) {
        Ok(x) => x,
        Err(_) => return Ok(()),
    };
    for item in rd.flatten() {
        let p = item.path();
        let Ok(md) = std::fs::symlink_metadata(&p) else { continue };
        if md.file_type().is_symlink() { continue; }
        if md.is_dir() {
            collect(root, &p, out)?;
        } else if md.is_file() {
            let rel = p.strip_prefix(root).unwrap_or(Path::new("")).to_string_lossy().into_owned();
            let mtime = md.modified().ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs()).unwrap_or(0);
            out.push(ManifestItem { rel_path: rel, size: md.len(), mtime });
        }
    }
    Ok(())
}

/// 写清单到目标目录并 fsync
pub fn write(m: &Manifest, target_dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(target_dir)?;
    let path = target_dir.join(FILE_NAME);
    let json = serde_json::to_string_pretty(m)
        .map_err(|e| Error::Other(e.to_string()))?;

    let tmp = path.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(json.as_bytes())?;
        f.flush()?;
        f.sync_all()?; // 必须落盘
    }
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

pub fn read(target_dir: &Path) -> Result<Option<Manifest>> {
    let p = target_dir.join(FILE_NAME);
    if !p.exists() { return Ok(None); }
    let s = std::fs::read_to_string(&p)?;
    let m = serde_json::from_str(&s).map_err(|e| Error::Other(format!("清单解析失败: {e}")))?;
    Ok(Some(m))
}

/// 清单里的总字节
pub fn total_bytes(m: &Manifest) -> u64 {
    m.items.iter().map(|i| i.size).sum()
}

/// 清单项数
pub fn total_files(m: &Manifest) -> u64 {
    m.items.len() as u64
}
