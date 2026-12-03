// 领域模型：扫描、链接、迁移共用的数据结构

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 扫描出的一个目录节点
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirEntry {
    pub path: PathBuf,
    pub name: String,
    /// 逻辑大小（文件大小之和）
    pub logical_size: u64,
    /// 实际占用（考虑压缩 / 稀疏文件）
    pub physical_size: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub children: Vec<DirEntry>,
}

impl DirEntry {
    pub fn new(path: PathBuf) -> Self {
        let name = path.file_name().map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        Self { path, name, logical_size: 0, physical_size: 0, file_count: 0, dir_count: 0, children: vec![] }
    }
}

/// 文件类型统计项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeStat {
    pub ext: String,
    pub count: u64,
    pub size: u64,
}

/// 扫描进度
#[derive(Debug, Clone, Copy)]
pub struct ScanProgress {
    pub files_done: u64,
    pub bytes_done: u64,
}

/// 链接类型
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind { Junction, Symlink }

/// 一个已建立的链接记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkRecord {
    pub id: i64,
    pub original: PathBuf,
    pub target: PathBuf,
    pub kind: LinkKind,
    pub created_at: String,
    pub size_bytes: u64,
    pub healthy: bool,
}

/// 迁移任务状态
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrateState {
    Pending,
    Copying,
    Verifying,
    Linking,
    Done,
    Failed,
    RolledBack,
}

/// 迁移进度
#[derive(Debug, Clone, Copy)]
pub struct MigrateProgress {
    pub state: MigrateState,
    pub bytes_copied: u64,
    pub bytes_total: u64,
    pub files_copied: u64,
    pub files_total: u64,
}

/// 迁移任务请求
#[derive(Debug, Clone)]
pub struct MigrateRequest {
    pub source: PathBuf,
    pub target: PathBuf,
    pub kind: LinkKind,
    pub verify: VerifyLevel,
    pub keep_source_hours: u32,
    pub dry_run: bool,
    pub rebuild_index: bool,
}

/// 校验等级
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum VerifyLevel { Fast, Standard, Strict }

/// 回滚清单（写盘后才能删源）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub created_at: String,
    pub source: PathBuf,
    pub target: PathBuf,
    pub link_kind: LinkKind,
    pub items: Vec<ManifestItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestItem {
    pub rel_path: String,
    pub size: u64,
    pub mtime: u64,
}

/// 压缩档位
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CompressLevel { Light, Balanced, Extreme }

/// 可压缩性判断结果
#[derive(Debug, Clone)]
pub struct CompressEstimate {
    pub total_bytes: u64,
    pub compressible_bytes: u64,
    pub estimated_saved: u64,
    pub ratio_percent: u8,
    pub recommendation: String,
}

/// 文件搜索结果
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub path: PathBuf,
    pub size: u64,
    pub mtime: u64,
    pub is_dir: bool,
}
