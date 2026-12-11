//! 义务生成测试 — RFC-027 §2.3、§12.3
//!
//! 判据：规格按顺序生成稳定编号；目标文本能读出命题/期望类型。

use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::term::Term;
use crate::middle::verification::obligation::{Goal, ObligationOrigin, ObligationSet, Spec};

use super::support::{eq_type, nat, nat_type, span};

#[test]
fn test_obligation_set_from_specs_assigns_sequential_ids() {
    // Arrange
    let proposition = eq_type(nat_type(), nat(0), nat(0));
    let first = Spec::new("first", Goal::Prove(proposition.clone()))
        .with_candidate(proposition.clone())
        .with_span(span());
    assert_eq!(first.name(), "first", "规格名必须可读回");
    assert_eq!(
        first.goal().proposition(),
        Some(&proposition),
        "Prove 目标应暴露命题"
    );
    assert!(first.candidate().is_some(), "规格候选必须可读回");
    assert_eq!(first.context().len(), 0, "默认规格上下文为空");
    assert_eq!(first.span(), span(), "规格位置必须可读回");
    assert_eq!(
        first.origin(),
        &ObligationOrigin::Spec {
            name: "first".to_string()
        },
        "默认来源应为规格名"
    );
    let specs = [
        first,
        Spec::new("second", Goal::Check(Term::sort(0))).with_span(span()),
    ];

    // Act
    let obligations = ObligationSet::from_specs(specs);

    // Assert
    let ids: Vec<u64> = obligations.iter().map(|item| item.id().index()).collect();
    assert_eq!(ids, vec![0, 1], "义务编号必须按规格顺序分配");
    assert_eq!(obligations.len(), 2, "两条规格应生成两个义务");
    assert!(!obligations.is_empty(), "非空集合不得报空");
    assert_eq!(
        obligations
            .iter()
            .nth(1)
            .and_then(|item| item.goal().expected_type()),
        Some(&Term::sort(0)),
        "Check 目标应暴露期望类型"
    );
}

#[test]
fn test_obligation_set_records_origin_and_context() {
    // Arrange
    let context = Context::new().push("x", nat_type(), false);
    let spec = Spec::new("refl", Goal::Prove(eq_type(nat_type(), nat(0), nat(0))))
        .with_context(context.clone())
        .with_span(span());

    // Act
    let obligations = ObligationSet::from_specs([spec]);
    let obligation = obligations.iter().next().expect("应生成一个义务");

    // Assert
    assert_eq!(
        obligation.origin(),
        &ObligationOrigin::Spec {
            name: "refl".to_string()
        },
        "义务来源必须记录规格名"
    );
    assert_eq!(obligation.context(), &context, "义务必须携带调用方的 Γ");
}

#[test]
fn test_goal_display_names_proposition_and_expected_type() {
    // Arrange
    let proposition = eq_type(nat_type(), nat(0), nat(0));
    let prove = Goal::Prove(proposition.clone());
    let check = Goal::Check(Term::sort(0));

    // Act
    let prove_text = prove.display_text();
    let check_text = check.display_text();

    // Assert
    assert_eq!(
        prove_text,
        proposition.to_string(),
        "Prove 目标文本必须就是命题本身"
    );
    assert!(
        check_text.contains("候选对"),
        "Check 目标文本必须说明在检查候选；实际: {check_text}"
    );
}
