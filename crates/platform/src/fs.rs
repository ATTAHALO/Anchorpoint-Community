// 文件系统：磁盘空间、长路径、卷信息

use anchorpoint_core::{Error, Result};
use std::path::Path;

/// 读取路径所在卷的剩余字节
pub fn free_space(path: &Path) -> Result<u64> {
    let root = path.ancestors().last().unwrap_or(path);
    let s = root.to_string_lossy();
    let mut free: u64 = 0;
    let mut total: u64 = 0;
    let mut total_free: u64 = 0;
    unsafe {
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        use windows::core::PCWSTR;
        let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free as *mut u64 as *mut _),
            Some(&mut total as *mut u64 as *mut _), Some(&mut total_free as *mut u64 as *mut _))
            .map_err(|e| Error::Win32 { code: e.code().0 as u32, message: e.message() })?;
    }
    Ok(free)
}

/// 卷总容量
pub fn total_space(path: &Path) -> Result<u64> {
    let root = path.ancestors().last().unwrap_or(path);
    let s = root.to_string_lossy();
    let mut free: u64 = 0;
    let mut total: u64 = 0;
    let mut total_free: u64 = 0;
    unsafe {
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        use windows::core::PCWSTR;
        let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free as *mut u64 as *mut _),
            Some(&mut total as *mut u64 as *mut _), Some(&mut total_free as *mut u64 as *mut _))
            .map_err(|e| Error::Win32 { code: e.code().0 as u32, message: e.message() })?;
    }
    Ok(total)
}

/// 是否 NTFS（Junction 仅在 NTFS 上可用）
pub fn is_ntfs(path: &Path) -> bool {
    let root = path.ancestors().last().unwrap_or(path);
    let s = root.to_string_lossy();
    let mut name_buf = [0u16; 64];
    unsafe {
        use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
        use windows::core::PCWSTR;
        let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        let ok = GetVolumeInformationW(
            PCWSTR(wide.as_ptr()),
            None,
            None,
            None,
            None,
            Some(&mut name_buf),
        ).is_ok();
        if !ok { return false; }
    }
    let fs_name = String::from_utf16_lossy(&name_buf)
        .trim_end_matches('\0').to_string();
    fs_name.eq_ignore_ascii_case("NTFS")
}

/// 把路径转为 `\\?\` 长路径前缀形式
pub fn to_long_path(p: &Path) -> std::path::PathBuf {
    let s = p.to_string_lossy();
    if s.starts_with(r"\\?\") { return p.to_path_buf(); }
    if s.starts_with(r"\\") {
        return std::path::PathBuf::from(format!(r"\\?\UNC\{}", &s[2..]));
    }
    std::path::PathBuf::from(format!(r"\\?\{}", s))
}
