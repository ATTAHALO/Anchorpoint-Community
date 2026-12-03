// 权限：判断是否已提权、是否具备符号链接特权

use windows::Win32::Foundation::{HANDLE, LUID};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TokenIntegrityLevel, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret = 0u32;
        let ok = GetTokenInformation(token, TokenElevation,
            Some(&mut elev as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut ret).is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
}

/// 符号链接特权：管理员或开发者模式均可
pub fn has_symlink_privilege() -> bool {
    if is_elevated() { return true; }
    // 开发者模式下通过注册表判断
    crate::registry::read_registry_string(
        "HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock", "AllowDevelopmentWithoutDevLicense",
    ).map(|v| v == "1").unwrap_or(false)
}

/// 当前进程完整性级别（仅调试用）
pub fn integrity_level() -> u32 {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return 0;
        }
        let mut buf = [0u8; 64];
        let mut ret = 0u32;
        let ok = GetTokenInformation(token, TokenIntegrityLevel, Some(buf.as_mut_ptr() as *mut _), 64, &mut ret).is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(token);
        if !ok { return 0; }
        let p = buf.as_ptr() as *const u32;
        *p
    }
}

#[allow(dead_code)]
fn _luid_size_check(_: LUID) {}
