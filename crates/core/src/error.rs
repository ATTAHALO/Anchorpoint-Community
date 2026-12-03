// 错误类型：全项目统一错误

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),

    #[error("路径不存在: {0}")]
    PathNotFound(String),

    #[error("路径不是目录: {0}")]
    NotADirectory(String),

    #[error("目标已在源目录内，禁止迁移")]
    TargetInsideSource,

    #[error("源目录已是一个链接，请先在链接管理中处理")]
    SourceIsLink,

    #[error("校验失败: {0}")]
    VerifyFailed(String),

    #[error("空间不足: 需要 {needed} 字节，可用 {available} 字节")]
    InsufficientSpace { needed: u64, available: u64 },

    #[error("需要管理员权限")]
    NeedElevation,

    #[error("需要开发者模式或管理员权限才能创建符号链接")]
    NeedSymlinkPrivilege,

    #[error("配置解析失败: {0}")]
    Config(String),

    #[error("规则库解析失败: {0}")]
    Rule(String),

    #[error("Win32 错误 {code}: {message}")]
    Win32 { code: u32, message: String },

    #[error("操作已取消")]
    Cancelled,

    #[error("{0}")]
    Other(String),
}

impl Error {
    pub fn win32(code: u32) -> Self {
        let message = std::io::Error::from_raw_os_error(code as i32).to_string();
        Error::Win32 { code, message }
    }
}
