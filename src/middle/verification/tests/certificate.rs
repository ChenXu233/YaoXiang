//! 证书测试 — RFC-027 §4.2、RFC-027b §2/§4
//!
//! 判据：备注不进哈希；三值裁决的谓词互斥。

use crate::middle::dep_core::term::Term;
use crate::middle::verification::certificate::{
    Certificate, CheckVerdict, Disproof, UnprovenReason,
};
use crate::middle::verification::obligation::Goal;
use crate::util::content_hash::ContentHash;

#[test]
fn test_certificate_note_does_not_change_signature_hash() {
    // Arrange
    let hash = ContentHash::of_text("signature");
    let goal = Goal::Check(Term::sort(0));

    // Act
    let without_note = Certificate::new(hash, goal.clone(), Term::constant("Money"));
    let with_note = without_note.clone().with_note("人读备注");

    // Assert
    assert_eq!(
        with_note.signature_hash(),
        without_note.signature_hash(),
        "备注不得改变证书声明的签名哈希"
    );
    assert_eq!(with_note.note(), Some("人读备注"), "备注应可读回");
}

#[test]
fn test_verdict_predicates_are_mutually_exclusive() {
    // Arrange
    let proved: CheckVerdict<u8> = CheckVerdict::Proved(1);
    let disproved: CheckVerdict<u8> = CheckVerdict::Disproved(Disproof::new(vec![], "x > 0"));
    let unproven: CheckVerdict<u8> = CheckVerdict::Unproven(UnprovenReason::NoCandidate);

    // Act & Assert
    assert!(proved.is_proved(), "Proved 应只命中 is_proved");
    assert!(!proved.is_disproved(), "Proved 不得命中 is_disproved");
    assert!(!proved.is_unproven(), "Proved 不得命中 is_unproven");
    assert!(disproved.is_disproved(), "Disproved 应只命中 is_disproved");
    assert!(unproven.is_unproven(), "Unproven 应只命中 is_unproven");
}

#[test]
fn test_unproven_reason_display_includes_mechanical_cause() {
    // Arrange
    let reason = UnprovenReason::SignatureHashMismatch {
        expected: ContentHash::of_text("a"),
        found: ContentHash::of_text("b"),
    };

    // Act
    let text = reason.to_string();

    // Assert
    assert!(
        text.contains("签名哈希"),
        "签名不符必须点名签名哈希；实际: {text}"
    );
}

#[test]
fn test_check_verdict_bridges_losslessly_to_sema_proof_result() {
    use crate::frontend::core::sema::proof::verdict::ProofFailure;
    use crate::util::span::{Position, Span};

    // Arrange
    let span = Span::new(
        Position::with_offset(2, 1, 10),
        Position::with_offset(2, 8, 17),
    );
    let proved: CheckVerdict<u8> = CheckVerdict::Proved(1);
    let disproved: CheckVerdict<u8> = CheckVerdict::Disproved(Disproof::new(
        vec![("x".to_string(), "0".to_string())],
        "x > 0",
    ));
    let unproven: CheckVerdict<u8> = CheckVerdict::Unproven(UnprovenReason::NoCandidate);

    // Act
    let r_proved = proved.to_proof_result(Some(span));
    let r_disproved = disproved.to_proof_result(Some(span));
    let r_unproven = unproven.to_proof_result(Some(span));

    // Assert
    assert!(r_proved.is_ok(), "Proved 桥接后必须为 Ok(())");
    match r_disproved {
        Err(ProofFailure::Disproved(model)) => {
            assert_eq!(model.constraint, "x > 0", "Disproved 约束文本不得丢失");
            assert_eq!(
                model.assignments,
                vec![("x".to_string(), "0".to_string())],
                "Disproved 反例赋值不得丢失"
            );
            let diag = model.into_diagnostic();
            assert_eq!(diag.code, "E4018", "桥接诊断码应为 E4018");
            assert!(
                diag.counterexample.is_some(),
                "桥接诊断必须携带结构化 counterexample"
            );
        }
        other => panic!("Disproved 必须无损转为 ProofFailure::Disproved，实际: {other:?}"),
    }
    assert!(
        matches!(r_unproven, Err(ProofFailure::Unproven { .. })),
        "Unproven 必须无损转为 ProofFailure::Unproven，实际: {r_unproven:?}"
    );
}
