//! 前端类型与依赖核心之间的迁移层（A-05）
//!
//! 本模块是 TCB-2 的边界：它把 MonoType/DepFn/PolyType 翻译成核心项，并给出
//! core/legacy 的显式分类；内核不依赖本模块。
//!
//! - [migrate]：lowerer、谓词接口与迁移分类账。

pub mod migrate;

#[cfg(test)]
mod tests;

pub use migrate::{Lowerer, MigrateError, MigrationLedger, NoPredicates, PredicateLowering, Route};
