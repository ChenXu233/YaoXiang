//! 证书与三值裁决（RFC-027 §4.2 / §4.3 / RFC-027b §4）
//!
//! 原型的证书是「签名哈希 + 目标 + 证明项/候选」；`ProofStep` 步骤重放留到
//! 外部 lemma/公理库落地时再加（RFC-027b §4 的外部路径）。判定结果用三值代数，
//! 但本内核的证明项路径只产出 `Proved` / `Unproven`；`Disproved` 由 producer 的
//! 反例路径构造（C-03 审计用），不在 proof term 路径伪造。

use std::fmt;

use crate::middle::dep_core::check::Checked;
use crate::middle::dep_core::error::CheckError;
use crate::middle::dep_core::term::Term;
use crate::util::content_hash::ContentHash;

use super::obligation::Goal;

/// 待检查证书（producer 的候选，不可信）。
#[derive(Clone, Debug)]
pub struct Certificate {
    signature_hash: ContentHash,
    goal: Goal,
    witness: Term,
    note: Option<String>,
}

impl Certificate {
    /// 构造证书。
    pub fn new(
        signature_hash: ContentHash,
        goal: Goal,
        witness: Term,
    ) -> Self {
        Certificate {
            signature_hash,
            goal,
            witness,
            note: None,
        }
    }

    /// 人读备注：落盘可带，不进任何哈希/判定（RFC-027b §2）。
    pub fn with_note(
        mut self,
        note: impl Into<String>,
    ) -> Self {
        self.note = Some(note.into());
        self
    }

    /// 证书声明的签名哈希。
    pub fn signature_hash(&self) -> ContentHash {
        self.signature_hash
    }

    /// 证书声明的目标。
    pub fn goal(&self) -> &Goal {
        &self.goal
    }

    /// 证明项/候选。
    pub fn witness(&self) -> &Term {
        &self.witness
    }

    /// 备注。
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }
}

/// 通过内核检查的证书。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckedCertificate {
    signature_hash: ContentHash,
    goal: Goal,
    witness: Checked,
}

impl CheckedCertificate {
    /// 构造检查结果（仅内核用）。
    pub(crate) fn new(
        signature_hash: ContentHash,
        goal: Goal,
        witness: Checked,
    ) -> Self {
        CheckedCertificate {
            signature_hash,
            goal,
            witness,
        }
    }

    /// 签名哈希。
    pub fn signature_hash(&self) -> ContentHash {
        self.signature_hash
    }

    /// 目标。
    pub fn goal(&self) -> &Goal {
        &self.goal
    }

    /// 通过检查的项。
    pub fn witness(&self) -> &Checked {
        &self.witness
    }
}

/// 三值裁决（RFC-027 §4.3）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckVerdict<T> {
    /// 内核接受。
    Proved(T),
    /// 已核验的反例。
    Disproved(Disproof),
    /// 给定规则/预算内无法证明（不等于为假）。
    Unproven(UnprovenReason),
}

impl<T> CheckVerdict<T> {
    /// 是否 Proved。
    pub fn is_proved(&self) -> bool {
        matches!(self, CheckVerdict::Proved(_))
    }

    /// 是否 Unproven。
    pub fn is_unproven(&self) -> bool {
        matches!(self, CheckVerdict::Unproven(_))
    }

    /// 是否 Disproved。
    pub fn is_disproved(&self) -> bool {
        matches!(self, CheckVerdict::Disproved(_))
    }

    /// 无损桥接到 `sema/proof` 的统一三值裁决 [`crate::frontend::core::sema::proof::verdict::ProofResult`]
    /// （Phase 3 Slice 3.4）：保持 `middle/verification`（TCB-0 内核验证）与前端证明管道
    /// 在诊断与反例模型口径上完全单源对齐。
    pub fn to_proof_result(
        &self,
        span: Option<crate::util::span::Span>,
    ) -> crate::frontend::core::sema::proof::verdict::ProofResult {
        use crate::frontend::core::sema::proof::verdict::{
            BudgetReport, ProofFailure, UnprovenReason as SemaUnprovenReason,
        };
        match self {
            CheckVerdict::Proved(_) => Ok(()),
            CheckVerdict::Disproved(disproof) => {
                Err(ProofFailure::Disproved(disproof.to_disproof_model(span)))
            }
            CheckVerdict::Unproven(reason) => Err(ProofFailure::Unproven {
                reason: SemaUnprovenReason::BeyondKernel(reason.to_string()),
                proof_calls: Vec::new(),
                budget: BudgetReport {
                    steps_used: 0,
                    steps_limit: 0,
                },
                subject: None,
                span,
            }),
        }
    }
}

/// 已核验反例（模型只进诊断，不进任何哈希）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disproof {
    model: Vec<(String, String)>,
    constraint: String,
}

impl Disproof {
    /// 构造反例。
    pub fn new(
        model: Vec<(String, String)>,
        constraint: impl Into<String>,
    ) -> Self {
        Disproof {
            model,
            constraint: constraint.into(),
        }
    }

    /// 反例赋值。
    pub fn model(&self) -> &[(String, String)] {
        &self.model
    }

    /// 被证伪的约束文本。
    pub fn constraint(&self) -> &str {
        &self.constraint
    }

    /// 转换为前端证明管道共享的 [`crate::frontend::core::sema::proof::verdict::DisproofModel`]。
    pub fn to_disproof_model(
        &self,
        span: Option<crate::util::span::Span>,
    ) -> crate::frontend::core::sema::proof::verdict::DisproofModel {
        use crate::frontend::core::sema::proof::verdict::{DisproofKind, DisproofModel};
        DisproofModel {
            kind: DisproofKind::PredicateViolation,
            assignments: self.model.clone(),
            constraint: self.constraint.clone(),
            span,
            predicate_span: None,
        }
    }
}

/// 无法证明的原因（机械面，不渲染用户文案）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnprovenReason {
    /// 证书签名哈希与当前签名不符。
    SignatureHashMismatch {
        expected: ContentHash,
        found: ContentHash,
    },
    /// 证书目标与义务目标不同一。
    GoalMismatch,
    /// 证明项引用了未在签名登记的 opaque 公理。
    UnregisteredAxiom { name: String },
    /// 内核拒绝（含类型不符、未审计 opaque、非命题等）。
    Kernel { error: CheckError },
    /// 燃料/步数预算耗尽。
    BudgetExceeded,
    /// producer 没有候选，且自动合成失败。
    NoCandidate,
}

impl fmt::Display for UnprovenReason {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            UnprovenReason::SignatureHashMismatch { expected, found } => {
                write!(f, "证书签名哈希不符：期望 {expected}，实际 {found}")
            }
            UnprovenReason::GoalMismatch => f.write_str("证书目标与义务目标不同一"),
            UnprovenReason::UnregisteredAxiom { name } => {
                write!(f, "证明项引用未登记公理 {name}")
            }
            UnprovenReason::Kernel { error } => write!(f, "内核拒绝：{error}"),
            UnprovenReason::BudgetExceeded => f.write_str("内核重放预算耗尽"),
            UnprovenReason::NoCandidate => f.write_str("producer 未给出候选证明"),
        }
    }
}
