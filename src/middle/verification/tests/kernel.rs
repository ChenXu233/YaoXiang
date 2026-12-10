//! 验证内核测试 — RFC-027 §4、§8.6；RFC-027b §4
//!
//! 判据：先验哈希再重放；目标必须同一；未登记公理拒绝；错误证明拒绝；
//! 预算耗尽落 Unproven 而非 panic。

use crate::middle::dep_core::signature::{Signature, Transparency};
use crate::middle::dep_core::term::{Space, Term};
use crate::middle::verification::certificate::{Certificate, CheckVerdict, UnprovenReason};
use crate::middle::verification::kernel::VerificationKernel;
use crate::middle::verification::obligation::{Goal, Obligation, ObligationSet, Spec};
use crate::middle::verification::signature::LogicSignature;
use crate::util::content_hash::ContentHash;

use super::support::{empty_logic, eq_type, nat, nat_type, prelude, span};

fn reflexive_obligation() -> Obligation {
    ObligationSet::from_specs([
        Spec::new("refl", Goal::Prove(eq_type(nat_type(), nat(0), nat(0)))).with_span(span()),
    ])
    .iter()
    .next()
    .expect("应生成一个义务")
    .clone()
}

fn reflexive_certificate(
    logic: &LogicSignature,
    obligation: &Obligation,
) -> Certificate {
    Certificate::new(
        logic.hash(),
        obligation.goal().clone(),
        Term::apps(Term::constant("Eq.refl"), vec![nat_type(), nat(0)]),
    )
}

#[test]
fn test_verification_kernel_accepts_reflexive_equality_certificate() {
    // Arrange
    let signature = prelude();
    let logic = empty_logic();
    let obligation = reflexive_obligation();
    let certificate = reflexive_certificate(&logic, &obligation);
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");

    // Act
    let verdict = kernel.check(&obligation, &certificate);

    // Assert
    let CheckVerdict::Proved(checked) = verdict else {
        panic!("自反相等的合法证书必须通过；实际: {verdict:?}");
    };
    assert_eq!(
        checked.signature_hash(),
        logic.hash(),
        "检查结果必须携带签名哈希"
    );
    assert_eq!(checked.goal(), obligation.goal(), "检查结果必须携带目标");
    assert_eq!(
        checked.witness().space,
        Some(Space::Proof),
        "证明项读数应为 Proof"
    );
}

#[test]
fn test_verification_kernel_rejects_tampered_signature_hash() {
    // Arrange
    let signature = prelude();
    let logic = empty_logic();
    let obligation = reflexive_obligation();
    let certificate = Certificate::new(
        ContentHash::of_text("other-signature"),
        obligation.goal().clone(),
        Term::apps(Term::constant("Eq.refl"), vec![nat_type(), nat(0)]),
    );
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");

    // Act
    let verdict = kernel.check(&obligation, &certificate);

    // Assert
    assert!(
        matches!(
            verdict,
            CheckVerdict::Unproven(UnprovenReason::SignatureHashMismatch { .. })
        ),
        "换签名必须直接 Unproven；实际: {verdict:?}"
    );
}

#[test]
fn test_verification_kernel_rejects_goal_mismatch() {
    // Arrange
    let signature = prelude();
    let logic = empty_logic();
    let obligation = reflexive_obligation();
    let certificate = Certificate::new(
        logic.hash(),
        Goal::Prove(eq_type(nat_type(), nat(1), nat(1))),
        Term::apps(Term::constant("Eq.refl"), vec![nat_type(), nat(1)]),
    );
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");

    // Act
    let verdict = kernel.check(&obligation, &certificate);

    // Assert
    assert!(
        matches!(
            verdict,
            CheckVerdict::Unproven(UnprovenReason::GoalMismatch)
        ),
        "证书目标与义务目标不同一必须拒绝；实际: {verdict:?}"
    );
}

#[test]
fn test_verification_kernel_rejects_unregistered_axiom() {
    // Arrange
    let mut signature = prelude();
    let proposition = eq_type(nat_type(), nat(0), nat(0));
    signature
        .declare_axiom("trusted", proposition.clone(), Some(Space::Proof))
        .expect("公理应能登记");
    let logic = empty_logic();
    let obligation =
        ObligationSet::from_specs([
            Spec::new("trusted-spec", Goal::Prove(proposition.clone())).with_span(span())
        ])
        .iter()
        .next()
        .expect("应生成一个义务")
        .clone();
    let certificate = Certificate::new(
        logic.hash(),
        obligation.goal().clone(),
        Term::constant("trusted"),
    );
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");

    // Act
    let verdict = kernel.check(&obligation, &certificate);

    // Assert
    assert!(
        matches!(
            verdict,
            CheckVerdict::Unproven(UnprovenReason::UnregisteredAxiom { .. })
        ),
        "未登记公理不得进入 Proved 通道；实际: {verdict:?}"
    );
}

#[test]
fn test_verification_kernel_accepts_registered_axiom() {
    // Arrange
    let mut signature = prelude();
    let proposition = eq_type(nat_type(), nat(0), nat(0));
    signature
        .declare_axiom("trusted", proposition.clone(), Some(Space::Proof))
        .expect("公理应能登记");
    let logic = LogicSignature::of_axioms([crate::middle::dep_core::term::ConstId::new("trusted")]);
    let obligation =
        ObligationSet::from_specs([
            Spec::new("trusted-spec", Goal::Prove(proposition)).with_span(span())
        ])
        .iter()
        .next()
        .expect("应生成一个义务")
        .clone();
    let certificate = Certificate::new(
        logic.hash(),
        obligation.goal().clone(),
        Term::constant("trusted"),
    );
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");

    // Act
    let verdict = kernel.check(&obligation, &certificate);

    // Assert
    assert!(
        matches!(verdict, CheckVerdict::Proved(_)),
        "登记过的公理应能作为证明；实际: {verdict:?}"
    );
}

#[test]
fn test_verification_kernel_rejects_wrong_proof_term() {
    // Arrange
    let signature = prelude();
    let logic = empty_logic();
    let obligation = reflexive_obligation();
    let certificate = Certificate::new(
        logic.hash(),
        obligation.goal().clone(),
        Term::apps(Term::constant("Eq.refl"), vec![nat_type(), nat(1)]),
    );
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");

    // Act
    let verdict = kernel.check(&obligation, &certificate);

    // Assert
    assert!(
        matches!(
            verdict,
            CheckVerdict::Unproven(UnprovenReason::Kernel { .. })
        ),
        "错误证明项必须由内核拒绝；实际: {verdict:?}"
    );
}

#[test]
fn test_verification_kernel_budget_exhaustion_is_unproven() {
    // Arrange
    let signature = prelude();
    let logic = empty_logic();
    let obligation = reflexive_obligation();
    let certificate = reflexive_certificate(&logic, &obligation);
    let kernel = VerificationKernel::with_fuel(&logic, &signature, 0).expect("签名应合法");

    // Act
    let verdict = kernel.check(&obligation, &certificate);

    // Assert
    assert!(
        matches!(
            verdict,
            CheckVerdict::Unproven(UnprovenReason::BudgetExceeded)
        ),
        "预算耗尽必须落 Unproven(BudgetExceeded)；实际: {verdict:?}"
    );
}

#[test]
fn test_verification_kernel_check_type_accepts_record_type() {
    // Arrange
    let mut signature = prelude();
    signature
        .declare_definition(
            "Money",
            Term::sort(0),
            Term::record_type(vec![crate::middle::dep_core::term::FieldType::new(
                "amount",
                nat_type(),
            )]),
            Transparency::Transparent,
        )
        .expect("记录类型应能登记");
    let logic = empty_logic();
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");
    let context = crate::middle::dep_core::context::Context::new();

    // Act
    let verdict = kernel.check_type(&context, &Term::constant("Money"));

    // Assert
    assert!(
        matches!(verdict, CheckVerdict::Proved(_)),
        "记录类型应被接受为 Type；实际: {verdict:?}"
    );
}

#[test]
fn test_verification_kernel_check_type_rejects_term_of_data_type() {
    // Arrange
    let signature: Signature = prelude();
    let logic = empty_logic();
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");
    let context = crate::middle::dep_core::context::Context::new();

    // Act
    let verdict = kernel.check_type(&context, &nat(0));

    // Assert
    assert!(
        matches!(
            verdict,
            CheckVerdict::Unproven(UnprovenReason::Kernel { .. })
        ),
        "Nat 的居民不是类型，必须拒绝；实际: {verdict:?}"
    );
}
