//! 依赖类型核心（Π/Σ 核心，RFC-011c 的 core 层）
//!
//! 一套项世界：类型、命题、证明、程序都是 [term::Term]；Type_i 是 [term::Term::Sort]。
//! 本模块按 RFC-011c §5.10 位于前端语义与 IR 之间，只依赖 std，不依赖 MonoType/HM。
//!
//! - [term]：核心项、绑定、宇宙、用途读数与 de Bruijn 操作（A-01）
//! - [context]：类型上下文 Γ（A-01）
//! - [signature]：常量、定义、归纳族与递归子数据（A-01）
//! - [reduce]：whnf/归一化与定义相等（A-03）
//! - [check]：内核检查 Π/Σ/宇宙/累积性/归纳族（A-02）
//! - [elaborate]：双向 elaboration、元变量与隐式参数（A-04）
//!
//! 信任边界（RFC-011c §5.11）：内核（[check]）是唯一判定入口；元变量只存在于
//! [elaborate]，内核拒绝未解出的元变量。

pub mod check;
pub mod context;
pub mod elaborate;
pub mod erase;
pub mod error;
pub mod matching;
pub mod prelude;
pub mod reduce;
pub mod signature;
pub mod term;

pub use check::{Checked, Kernel, Proof, RecursorShape};
pub use context::{Context, Entry};
pub use elaborate::Elaborator;
pub use erase::{erase, ErasedField, ErasedRecursor, ErasedTerm};
pub use error::CheckError;
pub use matching::{Match, MatchArm};
pub use prelude::core_prelude;
pub use reduce::{is_defeq, normalize};
pub use signature::{ConstDecl, Constructor, Inductive, Signature, SpaceRule, Transparency};
pub use term::{
    join_space, Binder, ConstId, FieldType, FieldValue, Level, MetaId, Recursor, Space, Term,
    Universe,
};

#[cfg(test)]
mod tests;
