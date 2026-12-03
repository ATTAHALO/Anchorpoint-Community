// 目录符号链接

use anchorpoint_core::{Error, Result};
use std::path::Path;

pub fn create_dir_symlink(original: &Path, target: &Path) -> Result<()> {
    if !super::elevation::has_symlink_privilege() {
        return Err(Error::NeedSymlinkPrivilege);
    }
    let t = target.canonicalize().map_err(|_| Error::PathNotFound(target.to_string_lossy().into_owned()))?;
    std::os::windows::fs::symlink_dir(&t, original)
        .map_err(|e| Error::Other(format!("创建符号链接失败: {e}")))
}
