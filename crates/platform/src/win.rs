// Windows 平台实现

use anchorpoint_core::{Error, LinkKind, Result};
use std::path::Path;

// 这些模块与 win.rs 同级，用 path 属性显式指向，避免要求 win/ 子目录
#[path = "elevation.rs"]
pub mod elevation;
#[path = "fs.rs"]
pub mod fs;
#[path = "process.rs"]
pub mod process;
#[path = "registry.rs"]
pub mod registry;
#[path = "symlink.rs"]
pub mod symlink;

// 把子模块里的顶层函数提到 crate 根，保证 win / stub 两个平台的公开接口完全一致
pub use elevation::{has_symlink_privilege, is_elevated};
pub use fs::free_space;
pub use process::list_processes;
pub use registry::{delete_env_var, read_registry_string, set_env_var};

/// 单实例：命名互斥体，已存在则返回 false
pub fn acquire_single_instance(name: &str) -> bool {
    use std::sync::OnceLock;
    static HANDLE: OnceLock<usize> = OnceLock::new();
    unsafe {
        use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows::Win32::System::Threading::CreateMutexW;
        use windows::core::PCWSTR;
        let wide: Vec<u16> = format!("Local\\{name}").encode_utf16().chain(std::iter::once(0)).collect();
        let h = match CreateMutexW(None, true, PCWSTR(wide.as_ptr())) {
            Ok(h) => h,
            Err(_) => return true,
        };
        let already = GetLastError() == ERROR_ALREADY_EXISTS;
        if already {
            return false;
        }
        let _ = HANDLE.set(h.0 as usize);
        true
    }
}

/// 创建链接：Junction 免管理员，Symlink 需要特权
pub fn create_link(original: &Path, target: &Path, kind: LinkKind) -> Result<()> {
    if !target.exists() {
        return Err(Error::PathNotFound(target.to_string_lossy().into_owned()));
    }
    match kind {
        LinkKind::Junction => {
            junction::create(target, original)
                .map_err(|e| Error::Other(format!("创建 Junction 失败: {e}")))
        }
        LinkKind::Symlink => symlink::create_dir_symlink(original, target),
    }
}

/// 删除链接本身，不碰目标数据
pub fn remove_link(path: &Path) -> Result<()> {
    let md = std::fs::symlink_metadata(path)?;
    if !is_reparse_point(&md) {
        return Err(Error::Other("该路径不是链接".into()));
    }
    if md.is_dir() {
        std::fs::remove_dir(path)?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn is_reparse_point(md: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    md.file_attributes() & 0x400 != 0
}

/// 判断路径是否为 reparse point（Junction / Symlink / OneDrive 占位等）
pub fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|md| is_reparse_point(&md))
        .unwrap_or(false)
}

/// 读取链接目标
pub fn read_link_target(path: &Path) -> Result<Option<std::path::PathBuf>> {
    if !is_link(path) {
        return Ok(None);
    }
    std::fs::read_link(path).map(Some).map_err(Into::into)
}

/// 健康检查：链接可解析、目标存在、可列出目录
pub fn check_link_health(path: &Path) -> Result<bool> {
    let Some(target) = read_link_target(path)? else { return Ok(false) };
    if !target.exists() {
        return Ok(false);
    }
    match std::fs::read_dir(&target) {
        Ok(_) => Ok(true),
        Err(_) => Ok(false),
    }
}
