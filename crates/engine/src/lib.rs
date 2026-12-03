// 扫描引擎：目录遍历、类型统计、文件搜索、树图布局

pub mod finder;
pub mod scan;
pub mod treemap;
pub mod search;
pub mod index;
pub mod types;

pub use scan::{scan_dir, scan_with_progress, CancelToken};
pub use treemap::{Rect, TreemapNode, layout_treemap};
pub use search::{FileIndex, SearchQuery};
pub use index::IndexCache;
pub use types::{ext_of, is_compressible};
