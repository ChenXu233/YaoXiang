//! 三条规格规则的原型验证 — 设计纲要 §5.1a、RFC-027c §4.1
//!
//! 规则 1：Name: Type = ... 命名类型/类型族，体是类型表达式；
//! 规则 2：证明是返回命题类型的函数；
//! 规则 3：前置 = 参数类型；后置 = 返回类型。
//!
//! 原型在核心项上验证三条规则的形状：surface 语法到核心的 elaboration 属 P1/P2，
//! 本文件只断言「按规则写出的核心目标能被内核检查」。

use crate::middle::dep_core::term::Term;
use crate::middle::verification::certificate::CheckVerdict;
use crate::middle::verification::kernel::VerificationKernel;
use crate::middle::verification::obligation::{Goal, ObligationOrigin, ObligationSet, Spec};
use crate::middle::verification::producer::{DirectProducer, Producer};

use super::support::{
    empty_logic, eq_type, named, nat, nat_type, record, record_type, rule_signature, span,
};

fn check_with_candidate(
    signature: &crate::middle::dep_core::signature::Signature,
    goal: Goal,
    candidate: Term,
    origin: ObligationOrigin,
) -> CheckVerdict<crate::middle::verification::certificate::CheckedCertificate> {
    let logic = empty_logic();
    let obligations = ObligationSet::from_specs([Spec::new("rule", goal)
        .with_candidate(candidate)
        .with_origin(origin)
        .with_span(span())]);
    let obligation = obligations.iter().next().expect("应生成一个义务");
    let certificate = DirectProducer
        .produce(&logic, obligation)
        .expect("Check 目标应使用候选");
    let kernel = VerificationKernel::new(&logic, signature).expect("签名应合法");
    kernel.check(obligation, &certificate)
}

#[test]
fn test_rule1_named_record_type_and_type_family_are_types() {
    // Arrange：Money: Type = { amount: Nat, currency: Nat }；
    //          Positive: (x: Nat) -> Type = { x == x }
    let signature = rule_signature();
    let money = Term::constant("Money");
    let positive_at_zero = Term::app(Term::constant("Positive"), nat(0));

    // Act
    let record_verdict = check_with_candidate(
        &signature,
        Goal::Check(Term::sort(0)),
        money,
        ObligationOrigin::TypeWellFormed {
            name: "Money".to_string(),
        },
    );
    let family_verdict = check_with_candidate(
        &signature,
        Goal::Check(Term::sort(0)),
        positive_at_zero,
        ObligationOrigin::TypeWellFormed {
            name: "Positive".to_string(),
        },
    );

    // Assert
    assert!(
        matches!(record_verdict, CheckVerdict::Proved(_)),
        "规则 1：记录类型必须是 Type；实际: {record_verdict:?}"
    );
    assert!(
        matches!(family_verdict, CheckVerdict::Proved(_)),
        "规则 1：类型族应用必须是 Type；实际: {family_verdict:?}"
    );
}

#[test]
fn test_rule2_proof_is_function_returning_proposition() {
    // Arrange：refl: (n: Nat) -> Eq(Nat, n, n) = fun n => Eq.refl(Nat, n)
    let signature = rule_signature();
    let proposition_type = Term::pi(
        named("n"),
        nat_type(),
        eq_type(nat_type(), Term::var(0), Term::var(0)),
    );
    let proof = Term::lam(
        named("n"),
        nat_type(),
        Term::apps(Term::constant("Eq.refl"), vec![nat_type(), Term::var(0)]),
    );

    // Act
    let verdict = check_with_candidate(
        &signature,
        Goal::Check(proposition_type),
        proof,
        ObligationOrigin::Spec {
            name: "refl".to_string(),
        },
    );

    // Assert
    assert!(
        matches!(verdict, CheckVerdict::Proved(_)),
        "规则 2：返回命题的证明函数必须通过内核；实际: {verdict:?}"
    );
}

#[test]
fn test_rule2_wrong_proof_function_is_rejected() {
    // Arrange：证明体返回 Eq.refl(Nat, 0)，对 (n: Nat) -> Eq(Nat, n, n) 不成立
    let signature = rule_signature();
    let proposition_type = Term::pi(
        named("n"),
        nat_type(),
        eq_type(nat_type(), Term::var(0), Term::var(0)),
    );
    let wrong_proof = Term::lam(
        named("n"),
        nat_type(),
        Term::apps(Term::constant("Eq.refl"), vec![nat_type(), nat(0)]),
    );

    // Act
    let verdict = check_with_candidate(
        &signature,
        Goal::Check(proposition_type),
        wrong_proof,
        ObligationOrigin::Spec {
            name: "refl".to_string(),
        },
    );

    // Assert
    assert!(
        matches!(verdict, CheckVerdict::Unproven(_)),
        "规则 2：错误证明函数必须被拒绝；实际: {verdict:?}"
    );
}

#[test]
fn test_rule3_pre_is_parameter_type_and_post_is_return_type() {
    // Arrange：f: (x: Nat) -> (r: { value: Nat, proof: Eq(Nat, x, x) })
    //          = fun x => { value: x, proof: Eq.refl(Nat, x) }
    let signature = rule_signature();
    let post_type = record_type(vec![
        ("value", nat_type()),
        ("proof", eq_type(nat_type(), Term::var(1), Term::var(1))),
    ]);
    let function_type = Term::pi(named("x"), nat_type(), post_type);
    let body = Term::lam(
        named("x"),
        nat_type(),
        record(vec![
            ("value", Term::var(0)),
            (
                "proof",
                Term::apps(Term::constant("Eq.refl"), vec![nat_type(), Term::var(0)]),
            ),
        ]),
    );

    // Act
    let verdict = check_with_candidate(
        &signature,
        Goal::Check(function_type),
        body,
        ObligationOrigin::Precondition {
            function: "f".to_string(),
            parameter: "x".to_string(),
        },
    );

    // Assert
    assert!(
        matches!(verdict, CheckVerdict::Proved(_)),
        "规则 3：前置/后置类型必须能承载证明义务；实际: {verdict:?}"
    );
}

#[test]
fn test_rule3_wrong_postcondition_proof_is_rejected() {
    // Arrange：后置要求 Eq(Nat, x, x)，证明体却给 Eq.refl(Nat, 0)
    let signature = rule_signature();
    let post_type = record_type(vec![
        ("value", nat_type()),
        ("proof", eq_type(nat_type(), Term::var(1), Term::var(1))),
    ]);
    let function_type = Term::pi(named("x"), nat_type(), post_type);
    let body = Term::lam(
        named("x"),
        nat_type(),
        record(vec![
            ("value", Term::var(0)),
            (
                "proof",
                Term::apps(Term::constant("Eq.refl"), vec![nat_type(), nat(0)]),
            ),
        ]),
    );

    // Act
    let verdict = check_with_candidate(
        &signature,
        Goal::Check(function_type),
        body,
        ObligationOrigin::Postcondition {
            function: "f".to_string(),
        },
    );

    // Assert
    assert!(
        matches!(verdict, CheckVerdict::Unproven(_)),
        "规则 3：错误后置证明必须被拒绝；实际: {verdict:?}"
    );
}

#[test]
fn test_rule1_record_field_uses_dependent_field_type() {
    // Arrange：依赖记录 { value: Nat, proof: Eq(Nat, value, value) }
    let signature = rule_signature();
    let dependent_record = record_type(vec![
        ("value", nat_type()),
        ("proof", eq_type(nat_type(), Term::var(0), Term::var(0))),
    ]);
    let value = record(vec![
        ("value", nat(0)),
        (
            "proof",
            Term::apps(Term::constant("Eq.refl"), vec![nat_type(), nat(0)]),
        ),
    ]);

    // Act
    let verdict = check_with_candidate(
        &signature,
        Goal::Check(dependent_record),
        value,
        ObligationOrigin::TypeWellFormed {
            name: "DependentRecord".to_string(),
        },
    );

    // Assert
    assert!(
        matches!(verdict, CheckVerdict::Proved(_)),
        "规则 1：依赖记录的字段类型必须能承载证明；实际: {verdict:?}"
    );
}
