//! producer 出口测试 — RFC-027 §8.2、RFC-027b §5
//!
//! 判据：producer 只交候选；合成不出来返回 None；候选仍须内核检查。

use crate::middle::dep_core::term::Term;
use crate::middle::verification::certificate::CheckVerdict;
use crate::middle::verification::kernel::VerificationKernel;
use crate::middle::verification::obligation::{Goal, ObligationSet, Spec};
use crate::middle::verification::producer::{DirectProducer, Producer};

use super::support::{and_type, empty_logic, eq_type, nat, nat_type, prelude, span};

#[test]
fn test_direct_producer_synthesizes_reflexive_equality() {
    // Arrange
    let signature = prelude();
    let logic = empty_logic();
    let obligations = ObligationSet::from_specs([Spec::new(
        "refl",
        Goal::Prove(eq_type(nat_type(), nat(0), nat(0))),
    )
    .with_span(span())]);
    let obligation = obligations.iter().next().expect("应生成一个义务");
    let producer = DirectProducer;

    // Act
    let certificate = producer
        .produce(&logic, obligation)
        .expect("自反相等应能合成证书");
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");
    let verdict = kernel.check(obligation, &certificate);

    // Assert
    assert!(
        matches!(verdict, CheckVerdict::Proved(_)),
        "合成的自反相等证书必须通过内核；实际: {verdict:?}"
    );
}

#[test]
fn test_direct_producer_synthesizes_conjunction() {
    // Arrange
    let signature = prelude();
    let logic = empty_logic();
    let obligations = ObligationSet::from_specs([Spec::new(
        "conjunction",
        Goal::Prove(and_type(
            eq_type(nat_type(), nat(0), nat(0)),
            eq_type(nat_type(), nat(1), nat(1)),
        )),
    )
    .with_span(span())]);
    let obligation = obligations.iter().next().expect("应生成一个义务");
    let producer = DirectProducer;

    // Act
    let certificate = producer
        .produce(&logic, obligation)
        .expect("合取应能合成证书");
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");
    let verdict = kernel.check(obligation, &certificate);

    // Assert
    assert!(
        matches!(verdict, CheckVerdict::Proved(_)),
        "合成的合取证书必须通过内核；实际: {verdict:?}"
    );
}

#[test]
fn test_direct_producer_returns_none_for_open_goal() {
    // Arrange
    let logic = empty_logic();
    let obligations = ObligationSet::from_specs([Spec::new(
        "open",
        Goal::Prove(eq_type(nat_type(), nat(0), nat(1))),
    )
    .with_span(span())]);
    let obligation = obligations.iter().next().expect("应生成一个义务");
    let producer = DirectProducer;

    // Act
    let certificate = producer.produce(&logic, obligation);

    // Assert
    assert!(
        certificate.is_none(),
        "producer 不得为不可合成的目标伪造候选"
    );
}

#[test]
fn test_direct_producer_uses_candidate_for_check_goal() {
    // Arrange
    let logic = empty_logic();
    let candidate = Term::record_type(vec![]);
    let obligations = ObligationSet::from_specs([Spec::new("record", Goal::Check(Term::sort(0)))
        .with_candidate(candidate.clone())
        .with_span(span())]);
    let obligation = obligations.iter().next().expect("应生成一个义务");
    let producer = DirectProducer;

    // Act
    let certificate = producer
        .produce(&logic, obligation)
        .expect("Check 目标应使用候选");

    // Assert
    assert_eq!(
        certificate.witness(),
        &candidate,
        "Check 目标的候选必须原样进入证书"
    );
}
