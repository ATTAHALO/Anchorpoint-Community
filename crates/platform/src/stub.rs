// 非 Windows 平台的 stub，保证 cargo check 能过

use anchorpoint_core::{Error, LinkKind, Result};
use std::path::Path;

pub fn create_link(_original: &Path, _target: &Path, _kind: LinkKind) -> Result<()> {
    Err(Error::Other("仅支持 Windows".into()))
}

pub fn remove_link(_path: &Path) -> Result<()> {
    Err(Error::Other("仅支持 Windows".into()))
}

pub fn is_link(_path: &Path) -> bool { false }

pub fn read_link_target(_path: &Path) -> Result<Option<std::path::PathBuf>> { Ok(None) }

pub fn check_link_health(_path: &Path) -> Result<bool> { Ok(false) }

pub fn is_elevated() -> bool { false }

pub fn has_symlink_privilege() -> bool { false }

pub fn free_space(_path: &Path) -> Result<u64> { Err(Error::Other("仅支持 Windows".into())) }

pub fn list_processes() -> Vec<String> { vec![] }

pub fn read_registry_string(_root: &str, _sub: &str, _value: &str) -> Option<String> { None }

pub fn set_env_var(_name: &str, _value: &str) -> Result<()> {
    Err(Error::Other("仅支持 Windows".into()))
}

pub fn delete_env_var(_name: &str) -> Result<()> {
    Err(Error::Other("仅支持 Windows".into()))
}

pub fn disk_label(_path: &Path) -> Option<String> { None }

pub fn acquire_single_instance(_name: &str) -> bool { true }
