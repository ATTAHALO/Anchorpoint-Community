// Anchorpoint 平台层：所有 Win32 unsafe 调用集中在此 crate
// 非 Windows 平台提供 stub，保证 cargo check 在 Linux 上可运行

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
pub use stub::*;
