// 迁移引擎：复制 → 校验 → 写清单 → 删源 → 建链 → 健康检查
// 四步不可乱序，删源必须在校验与清单落盘之后

pub mod verify;
pub mod manifest;
pub mod migrate;
pub mod rollback;

pub use migrate::{Migrator, MigrateOutcome};
pub use rollback::rollback;
