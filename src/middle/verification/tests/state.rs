//! 诊断/证明状态测试 — RFC-027 §12.3、RFC-027b §8、设计纲要 §8.3
//!
//! 判据：Proved 不产诊断；Unproven → E4023 带命题/原因/位置；
//! Disproved → E4018 带反例约束。

use crate::middle::dep_core::check::Checked;
use crate::middle::dep_core::error::CheckError;
use crate::middle::dep_core::term::Term;
use crate::middle::verification::certificate::{
    CheckVerdict, CheckedCertificate, Disproof, UnprovenReason,
};
use crate::middle::verification::obligation::{Goal, ObligationSet, Spec};
use crate::middle::verification::state::{ObligationStatus, ProofState};

use super::support::{eq_type, nat, nat_type, span};

fn obligation() -> crate::middle::verification::obligation::Obligation {
    ObligationSet::from_specs([
        Spec::new("refl", Goal::Prove(eq_type(nat_type(), nat(0), nat(0)))).with_span(span()),
    ])
    .iter()
    .next()
    .expect("应生成一个义务")
    .clone()
}

fn proved() -> CheckVerdict<CheckedCertificate> {
    CheckVerdict::Proved(CheckedCertificate::new(
        crate::util::content_hash::ContentHash::of_text("signature"),
        Goal::Prove(eq_type(nat_type(), nat(0), nat(0))),
        Checked {
            term: Term::constant("Eq.refl"),
            ty: eq_type(nat_type(), nat(0), nat(0)),
            space: Some(crate::middle::dep_core::term::Space::Proof),
        },
    ))
}

#[test]
fn test_proof_state_reports_proved_without_diagnostic() {
    // Arrange
    let mut state = ProofState::new();
    state.record(obligation(), proved());

    // Act
    let diagnostics = state.diagnostics();
    let views = state.views();
    let summary = state.summary();

    // Assert
    assert!(diagnostics.is_empty(), "Proved 义务不得产诊断");
    assert_eq!(summary.proved, 1, "汇总应记一条 Proved");
    assert_eq!(views.len(), 1, "视图应有一条");
    assert_eq!(state.len(), 1, "状态应有一条记录");
    assert!(!state.is_empty(), "状态不应为空");
    let entry = state.iter().next().expect("应能遍历状态条目");
    assert_eq!(entry.obligation().id().index(), 0, "条目应携带义务");
    assert!(entry.verdict().is_proved(), "条目应携带裁决");
    assert_eq!(
        views[0].status,
        ObligationStatus::Proved,
        "视图状态应为 Proved"
    );
}

#[test]
fn test_proof_state_reports_unproven_as_e4023_with_span() {
    // Arrange
    let mut state = ProofState::new();
    state.record(
        obligation(),
        CheckVerdict::Unproven(UnprovenReason::Kernel {
            error: CheckError::NotAProposition { ty: nat_type() },
        }),
    );

    // Act
    let diagnostics = state.diagnostics();

    // Assert
    assert_eq!(diagnostics.len(), 1, "Unproven 必须产一条诊断");
    assert_eq!(diagnostics[0].code, "E4023", "Unproven 诊断码应为 E4023");
    assert_eq!(diagnostics[0].span, Some(span()), "诊断必须指向义务位置");
    assert!(
        diagnostics[0].message.contains("Eq"),
        "诊断必须带命题/目标；实际: {}",
        diagnostics[0].message
    );
}

#[test]
fn test_proof_state_reports_disproved_as_e4018() {
    // Arrange
    let mut state = ProofState::new();
    state.record(
        obligation(),
        CheckVerdict::Disproved(Disproof::new(
            vec![("x".to_string(), "0".to_string())],
            "x > 0",
        )),
    );

    // Act
    let diagnostics = state.diagnostics();
    let views = state.views();

    // Assert
    assert_eq!(diagnostics.len(), 1, "Disproved 必须产一条诊断");
    assert_eq!(diagnostics[0].code, "E4018", "Disproved 诊断码应为 E4018");
    assert!(
        diagnostics[0].message.contains("x > 0"),
        "诊断必须带反例约束；实际: {}",
        diagnostics[0].message
    );
    assert_eq!(
        views[0].status,
        ObligationStatus::Disproved,
        "视图状态应为 Disproved"
    );
}
