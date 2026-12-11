//! 诊断与证明状态接口（C-04）
//!
//! 证明状态是编译器 UX，不是第二套判定：每个条目只记录义务与内核裁决。
//! 诊断复用 E4023（无法证明）/ E4018（已核验反例），不新增错误码；
//! 每条诊断带命题、原因与位置（RFC-027 §12.3 / RFC-027b §8）。

use crate::util::diagnostic::codes::ErrorCodeDefinition;
use crate::util::diagnostic::Diagnostic;
use crate::util::span::Span;

use super::certificate::{CheckVerdict, CheckedCertificate};
use super::obligation::Obligation;

/// 义务状态。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ObligationStatus {
    /// 内核接受。
    Proved,
    /// 已核验反例。
    Disproved,
    /// 无法证明。
    Unproven,
}

/// 证明状态视图（给 LSP/CLI 的只读投影）。
#[derive(Clone, Debug)]
pub struct ObligationView {
    /// 义务编号文本。
    pub id: String,
    /// 来源文本。
    pub origin: String,
    /// 目标文本。
    pub goal: String,
    /// 状态。
    pub status: ObligationStatus,
    /// 失败原因（Proved 为 None）。
    pub reason: Option<String>,
    /// 位置。
    pub span: Span,
}

/// 证明状态汇总。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProofStateSummary {
    /// 通过数。
    pub proved: usize,
    /// 反例数。
    pub disproved: usize,
    /// 无法证明数。
    pub unproven: usize,
}

impl ProofStateSummary {
    /// 总义务数。
    pub fn total(&self) -> usize {
        self.proved + self.disproved + self.unproven
    }
}

/// 一个义务的裁决记录。
#[derive(Clone, Debug)]
pub struct ProofStateEntry {
    obligation: Obligation,
    verdict: CheckVerdict<CheckedCertificate>,
}

/// 证明状态。
#[derive(Clone, Debug, Default)]
pub struct ProofState {
    entries: Vec<ProofStateEntry>,
}

impl ProofState {
    /// 空状态。
    pub fn new() -> Self {
        ProofState {
            entries: Vec::new(),
        }
    }

    /// 记录一个裁决。
    pub fn record(
        &mut self,
        obligation: Obligation,
        verdict: CheckVerdict<CheckedCertificate>,
    ) {
        self.entries.push(ProofStateEntry {
            obligation,
            verdict,
        });
    }

    /// 条目数。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 遍历条目。
    pub fn iter(&self) -> impl Iterator<Item = &ProofStateEntry> {
        self.entries.iter()
    }

    /// 汇总。
    pub fn summary(&self) -> ProofStateSummary {
        let mut summary = ProofStateSummary::default();
        for entry in &self.entries {
            match &entry.verdict {
                CheckVerdict::Proved(_) => summary.proved += 1,
                CheckVerdict::Disproved(_) => summary.disproved += 1,
                CheckVerdict::Unproven(_) => summary.unproven += 1,
            }
        }
        summary
    }

    /// 只读视图。
    pub fn views(&self) -> Vec<ObligationView> {
        self.entries
            .iter()
            .map(|entry| {
                let (status, reason) = match &entry.verdict {
                    CheckVerdict::Proved(_) => (ObligationStatus::Proved, None),
                    CheckVerdict::Disproved(disproof) => (
                        ObligationStatus::Disproved,
                        Some(disproof.constraint().to_string()),
                    ),
                    CheckVerdict::Unproven(reason) => {
                        (ObligationStatus::Unproven, Some(reason.to_string()))
                    }
                };
                ObligationView {
                    id: entry.obligation.id().to_string(),
                    origin: entry.obligation.origin().to_string(),
                    goal: entry.obligation.goal().display_text(),
                    status,
                    reason,
                    span: entry.obligation.span(),
                }
            })
            .collect()
    }

    /// 失败诊断（Proved 不产诊断）。
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();
        for entry in &self.entries {
            match &entry.verdict {
                CheckVerdict::Proved(_) => {}
                CheckVerdict::Unproven(reason) => {
                    diagnostics.push(
                        ErrorCodeDefinition::unproven_general(
                            &entry.obligation.goal().display_text(),
                            &reason.to_string(),
                        )
                        .at(entry.obligation.span())
                        .build(),
                    );
                }
                CheckVerdict::Disproved(disproof) => {
                    // E4018 的模板把反例段拆成两个参数：assignments 与
                    // counterexample section。原型没有 DisproofModel，但复用同一
                    // 码位与同一 locale 键，不另造诊断形状（RFC-027 §12.3）。
                    let assignments = disproof
                        .model()
                        .iter()
                        .map(|(name, value)| format!("  {name} = {value}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    let builder = ErrorCodeDefinition::refinement_violated(disproof.constraint());
                    let builder = if assignments.is_empty() {
                        builder.param("counterexample", "")
                    } else {
                        builder
                            .param("assignments", assignments)
                            .param_from_key("counterexample", "E4018.counterexample.section")
                    };
                    diagnostics.push(builder.at(entry.obligation.span()).build());
                }
            }
        }
        diagnostics
    }
}

impl ProofStateEntry {
    /// 义务。
    pub fn obligation(&self) -> &Obligation {
        &self.obligation
    }

    /// 裁决。
    pub fn verdict(&self) -> &CheckVerdict<CheckedCertificate> {
        &self.verdict
    }
}
