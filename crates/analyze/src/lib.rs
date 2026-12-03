// 程序分析器：规则匹配 + 快照差分 + 缓存归属判定

pub mod match_rule;
pub mod diff;

pub use match_rule::{identify_by_process, identify_by_path, RuleHit};
pub use diff::{Snapshot, diff_snapshots, GrowthItem};
