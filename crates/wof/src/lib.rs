// WOF 透明压缩：调用系统 compact.exe
// 三档对应：Light=XPRESS4K(SSD自动升8K) / Balanced=XPRESS16K / Extreme=LZX

use anchorpoint_core::models::{CompressEstimate, CompressLevel};
use anchorpoint_core::{Error, Result};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algorithm {
    Xpress4k,
    Xpress8k,
    Xpress16k,
    Lzx,
}

impl Algorithm {
    pub fn as_str(&self) -> &'static str {
        match self {
            Algorithm::Xpress4k => "XPRESS4K",
            Algorithm::Xpress8k => "XPRESS8K",
            Algorithm::Xpress16k => "XPRESS16K",
            Algorithm::Lzx => "LZX",
        }
    }

    pub fn label_zh(&self) -> &'static str {
        match self {
            Algorithm::Xpress4k => "极速（省 10–25%）",
            Algorithm::Xpress8k => "平衡（省 20–40%）",
            Algorithm::Xpress16k => "强力（省 25–50%）",
            Algorithm::Lzx => "极限（省 30–60%）",
        }
    }
}

/// 档位 → 算法；SSD 上 Light 自动升到 8K
pub fn algorithm_for(level: CompressLevel, is_ssd: bool) -> Algorithm {
    match level {
        CompressLevel::Light => if is_ssd { Algorithm::Xpress8k } else { Algorithm::Xpress4k },
        CompressLevel::Balanced => Algorithm::Xpress16k,
        CompressLevel::Extreme => Algorithm::Lzx,
    }
}

/// 检测是否为固态盘（Windows 上用 PowerShell 查询，失败默认按 SSD 处理）
pub fn is_ssd(path: &Path) -> bool {
    #[cfg(windows)]
    {
        let drive = path.ancestors().last()
            .map(|p| p.to_string_lossy().trim_end_matches('\\').to_string())
            .unwrap_or_else(|| "C:".into());
        let script = format!(
            "(Get-PhysicalDisk | Where-Object {{$_.DeviceID -ne $null}} | Select-Object -First 1).MediaType"
        );
        let _ = drive;
        if let Ok(out) = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
        {
            let s = String::from_utf8_lossy(&out.stdout).to_lowercase();
            if s.contains("ssd") { return true; }
            if s.contains("hdd") { return false; }
        }
        true
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        true
    }
}

/// 压缩目录
pub fn compress(dir: &Path, algo: Algorithm, include_subdirs: bool) -> Result<()> {
    if !dir.is_dir() {
        return Err(Error::NotADirectory(dir.to_string_lossy().into_owned()));
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("compact.exe");
        cmd.arg("/c").arg("/a").arg("/i").arg("/f");
        cmd.arg(format!("/exe:{}", algo.as_str()));
        if include_subdirs {
            cmd.arg(format!("/s:{}", dir.display()));
        } else {
            cmd.arg(dir);
        }
        let out = cmd.output().map_err(|e| Error::Other(format!("调用 compact 失败: {e}")))?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr);
            return Err(Error::Other(format!("压缩失败: {msg}")));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (dir, algo, include_subdirs);
        Err(Error::Other("WOF 压缩仅支持 Windows".into()))
    }
}

/// 解压目录
pub fn decompress(dir: &Path, include_subdirs: bool) -> Result<()> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("compact.exe");
        cmd.arg("/u").arg("/i").arg("/f");
        if include_subdirs {
            cmd.arg(format!("/s:{}", dir.display()));
        } else {
            cmd.arg(dir);
        }
        let out = cmd.output().map_err(|e| Error::Other(format!("调用 compact 失败: {e}")))?;
        if !out.status.success() {
            return Err(Error::Other("解压失败".into()));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (dir, include_subdirs);
        Err(Error::Other("WOF 压缩仅支持 Windows".into()))
    }
}

/// 查询目录当前的压缩状态
pub fn query(dir: &Path) -> Result<String> {
    #[cfg(windows)]
    {
        let out = Command::new("compact.exe")
            .arg("/q").arg(format!("/s:{}", dir.display()))
            .output()
            .map_err(|e| Error::Other(format!("调用 compact 失败: {e}")))?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        Err(Error::Other("WOF 压缩仅支持 Windows".into()))
    }
}

/// 可压缩性预判：扫描目录，按扩展名估算能省多少
pub fn estimate(dir: &Path) -> Result<CompressEstimate> {
    let mut total = 0u64;
    let mut compressible = 0u64;
    let mut saved = 0u64;

    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&cur) else { continue };
        for it in rd.flatten() {
            let Ok(md) = std::fs::symlink_metadata(it.path()) else { continue };
            if md.file_type().is_symlink() { continue; }
            if md.is_dir() {
                stack.push(it.path());
            } else if md.is_file() {
                let ext = it.path().extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let size = md.len();
                total += size;
                if anchorpoint_engine::types::is_compressible(&ext) {
                    compressible += size;
                    let ratio = anchorpoint_engine::types::estimate_saving_ratio(&ext) as f64;
                    saved += (size as f64 * ratio) as u64;
                }
            }
        }
    }

    let ratio_percent = if total == 0 { 0 } else { ((saved as f64 / total as f64) * 100.0) as u8 };
    let recommendation = if ratio_percent < 5 {
        "该目录绝大部分是已压缩格式，压缩几乎无收益，建议跳过".to_string()
    } else if ratio_percent < 20 {
        "收益有限，仅在空间极度紧张时建议压缩".to_string()
    } else {
        format!(
            "预计可省 {}（{}%），建议压缩",
            anchorpoint_engine::types::human_size(saved), ratio_percent
        )
    };

    Ok(CompressEstimate {
        total_bytes: total,
        compressible_bytes: compressible,
        estimated_saved: saved,
        ratio_percent,
        recommendation,
    })
}
