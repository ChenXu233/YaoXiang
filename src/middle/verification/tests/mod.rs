//! 验证层原型测试（C-01/C-02/C-04）
//!
//! 规范来源：
//! - RFC-027 §4（Kernel::check）、§4.2（证书）、§8.2（producer 出口）、§12.3（诊断）
//! - RFC-027b §4（验证面契约）、§5（producer 出口）、§8（诊断）
//! - RFC-011c §5.8（内核入口）
//! - docs/src/dev/design/verification.md §5.1a（三条规格规则）、§8.3（诊断/证明状态）

mod certificate;
mod kernel;
mod obligation;
mod pipeline;
mod producer;
mod signature;
mod state;
mod support;
mod three_rules;
