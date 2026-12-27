//! 模块系统测试 — 规范来源：docs/src/reference/language-spec/modules.md、RFC-029、RFC-036 §4
//!
//! 子模块测试：
//! - registry：模块注册表的导出面与**导出粒度**判据（#493）

mod borrow_summary;
mod lifecycle_contracts;
mod registry;
mod symbol;
mod type_def_payload;
