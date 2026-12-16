//! 验证层原型（C-01 / C-02 / C-04）
//!
//! 本模块是设计纲要 `docs/src/dev/design/verification.md` §10.0 的 C 轨道原型：
//! 在已落地的 Π/Σ 核心（`middle/dep_core`）上跑通「义务 → producer 候选 → 内核检查
//! → 三值裁决 → 证明状态」这条管道，而不是接入生产编译路径。
//!
//! 边界（原型而非生产实现）：
//! - 判定入口只有 [kernel::VerificationKernel]；它把证明项交给
//!   `dep_core::Kernel`，自身只做签名哈希、目标同一性与公理白名单三项机械检查。
//! - 义务来自 [obligation::Spec]；surface 精化谓词到核心项的 lowering 属 P1/P2，
//!   本原型不假装已经接通（见 `docs/src/dev/design/verification.md` §1.2.4）。
//! - 诊断复用 E4023 / E4018（统一走 `ErrorCodeDefinition::refinement_violated_with_counterexample`
//!   与 `CheckVerdict::to_proof_result` 单源桥接至 `sema/proof::verdict::ProofResult`），不新增错误码
//!   （RFC-027 §12.3 / RFC-027b §8）；`middle/dep_core` 自身保持零外部求解器依赖（TCB-0）。
//!
//! 规则来源：RFC-027 §4（Kernel::check）、RFC-027b §4（验证面契约）、
//! RFC-011c §5.8（内核入口）、设计纲要 §5.1a（三条规格规则）与 §8.3（诊断/证明状态）。

pub mod certificate;
pub mod kernel;
pub mod obligation;
pub mod producer;
pub mod signature;
pub mod state;

pub use certificate::{Certificate, CheckVerdict, CheckedCertificate, Disproof, UnprovenReason};
pub use kernel::VerificationKernel;
pub use obligation::{Goal, Obligation, ObligationId, ObligationOrigin, ObligationSet, Spec};
pub use producer::{DirectProducer, Producer};
pub use signature::LogicSignature;
pub use state::{ObligationStatus, ObligationView, ProofState, ProofStateSummary};

#[cfg(test)]
mod tests;
