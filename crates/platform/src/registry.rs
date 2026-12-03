// 注册表：只读查询 + 用户级环境变量写入

use anchorpoint_core::{Error, Result};
use windows::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegSetValueExW, RegCreateKeyExW,
};

fn root_key(name: &str) -> Option<HKEY> {
    match name {
        "HKLM" => Some(HKEY_LOCAL_MACHINE),
        "HKCU" => Some(HKEY_CURRENT_USER),
        _ => None,
    }
}

pub fn read_registry_string(root: &str, sub: &str, value: &str) -> Option<String> {
    let hkey = root_key(root)?;
    let sub_w: Vec<u16> = sub.encode_utf16().chain(std::iter::once(0)).collect();
    let val_w: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = [0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    unsafe {
        let hr = RegGetValueW(hkey, windows::core::PCWSTR(sub_w.as_ptr()),
            windows::core::PCWSTR(val_w.as_ptr()), windows::Win32::System::Registry::RRF_RT_REG_SZ,
            None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size));
        if hr.is_err() { return None; }
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// 写入用户级环境变量（HKCU\Environment），不影响系统级
pub fn set_env_var(name: &str, value: &str) -> Result<()> {
    let sub_w: Vec<u16> = "Environment".encode_utf16().chain(std::iter::once(0)).collect();
    let name_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let value_w: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut key = HKEY::default();
        let hr = RegCreateKeyExW(HKEY_CURRENT_USER, windows::core::PCWSTR(sub_w.as_ptr()), 0,
            None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None);
        if hr.is_err() { return Err(Error::Other("打开 HKCU\\Environment 失败".into())); }
        let hr = RegSetValueExW(key, windows::core::PCWSTR(name_w.as_ptr()), 0, REG_SZ,
            Some(std::slice::from_raw_parts(value_w.as_ptr() as *const u8, value_w.len() * 2)));
        let _ = RegCloseKey(key);
        if hr.is_err() { return Err(Error::Other(format!("写入环境变量 {name} 失败"))); }
    }
    Ok(())
}

pub fn delete_env_var(name: &str) -> Result<()> {
    let sub_w: Vec<u16> = "Environment".encode_utf16().chain(std::iter::once(0)).collect();
    let name_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut key = HKEY::default();
        let hr = RegOpenKeyExW(HKEY_CURRENT_USER, windows::core::PCWSTR(sub_w.as_ptr()), 0, KEY_SET_VALUE, &mut key);
        if hr.is_err() { return Err(Error::Other("打开 HKCU\\Environment 失败".into())); }
        let hr = windows::Win32::System::Registry::RegDeleteValueW(key, windows::core::PCWSTR(name_w.as_ptr()));
        let _ = RegCloseKey(key);
        if hr.is_err() { return Err(Error::Other(format!("删除环境变量 {name} 失败"))); }
    }
    Ok(())
}

/// 枚举 HKLM Uninstall 键下的已安装软件（名称、安装位置、版本）
pub fn list_installed_apps() -> Vec<InstalledApp> {
    let mut out = Vec::new();
    for (root, sub) in [
        ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        ("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        let Some(hkey) = root_key(root) else { continue };
        let sub_w: Vec<u16> = sub.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(hkey, windows::core::PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut key).is_err() {
                continue;
            }
            for idx in 0..2048u32 {
                let mut name = [0u16; 512];
                let mut len = name.len() as u32;
                use windows::Win32::System::Registry::RegEnumKeyExW;
                if RegEnumKeyExW(key, idx, windows::core::PWSTR(name.as_mut_ptr()), &mut len,
                    None, windows::core::PWSTR::null(), None, None).is_err() { break; }
                let subkey_name = String::from_utf16_lossy(&name[..len as usize]);
                let full = format!("{sub}\\{subkey_name}");
                let get = |v: &str| read_registry_string(root, &full, v);
                let Some(display) = get("DisplayName") else { continue };
                out.push(InstalledApp {
                    name: display,
                    version: get("DisplayVersion").unwrap_or_default(),
                    publisher: get("Publisher").unwrap_or_default(),
                    install_location: get("InstallLocation").unwrap_or_default(),
                    uninstall: get("UninstallString").unwrap_or_default(),
                });
            }
            let _ = RegCloseKey(key);
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub install_location: String,
    pub uninstall: String,
}
