//! 端到端原型管道 — C-01 验收
//!
//! 判据：规格 → 义务 → producer 候选 → 内核检查 → 证明状态，一条链跑通；
//! 每个 Proved 都能追到内核，且诊断面为空。

use crate::middle::verification::certificate::CheckVerdict;
use crate::middle::verification::kernel::VerificationKernel;
use crate::middle::verification::obligation::{Goal, ObligationSet, Spec};
use crate::middle::verification::producer::{DirectProducer, Producer};
use crate::middle::verification::state::{ObligationStatus, ProofState};

use super::support::{
    and_type, empty_logic, eq_type, nat, nat_type, prelude, rule_signature, span,
};

#[test]
fn test_verification_pipeline_proves_specs_end_to_end() {
    // Arrange：两条规格——自反相等与合取
    let signature = prelude();
    let logic = empty_logic();
    let obligations = ObligationSet::from_specs([
        Spec::new("refl", Goal::Prove(eq_type(nat_type(), nat(0), nat(0)))).with_span(span()),
        Spec::new(
            "conjunction",
            Goal::Prove(and_type(
                eq_type(nat_type(), nat(0), nat(0)),
                eq_type(nat_type(), nat(1), nat(1)),
            )),
        )
        .with_span(span()),
    ]);
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");
    let producer = DirectProducer;
    let mut state = ProofState::new();

    // Act：逐条 producer → 内核 → 证明状态
    for obligation in obligations.iter() {
        let certificate = producer
            .produce(&logic, obligation)
            .expect("两条规格都应能合成候选");
        let verdict = kernel.check(obligation, &certificate);
        state.record(obligation.clone(), verdict);
    }

    // Assert：全部 Proved，且诊断面为空
    let summary = state.summary();
    assert_eq!(summary.proved, 2, "两条规格都应通过内核");
    assert_eq!(summary.unproven, 0, "不应有无法证明的义务");
    assert!(
        state.diagnostics().is_empty(),
        "Proved 义务不得产诊断；实际: {:?}",
        state.diagnostics()
    );
    let statuses: Vec<ObligationStatus> = state.views().iter().map(|view| view.status).collect();
    assert_eq!(
        statuses,
        vec![ObligationStatus::Proved, ObligationStatus::Proved],
        "证明状态视图应逐条反映内核裁决"
    );
}

#[test]
fn test_obligation_generation_from_core_definition_is_kernel_checked() {
    // Arrange：从已登记的核心定义 Positive 生成「检查定义体对定义类型」义务
    let signature = rule_signature();
    let logic = empty_logic();
    let spec = Spec::from_definition(&signature, "Positive")
        .expect("Positive 定义应能生成义务")
        .with_span(span());
    let obligations = ObligationSet::from_specs([spec]);
    let obligation = obligations.iter().next().expect("应生成一个义务");
    let producer = DirectProducer;

    // Act
    let certificate = producer
        .produce(&logic, obligation)
        .expect("定义体应作为候选进入证书");
    let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");
    let verdict = kernel.check(obligation, &certificate);

    // Assert
    assert!(
        matches!(verdict, CheckVerdict::Proved(_)),
        "已登记定义生成的目标应通过内核；实际: {verdict:?}"
    );
}

#[test]
fn test_verification_pipeline_marks_unsynthesizable_spec_unproven() {
    // Arrange：一个 producer 合成不出来的开放目标
    let signature = prelude();
    let logic = empty_logic();
    let obligations = ObligationSet::from_specs([Spec::new(
        "open",
        Goal::Prove(eq_type(nat_type(), nat(0), nat(1))),
    )
    .with_span(span())]);
    let obligation = obligations.iter().next().expect("应生成一个义务");
    let producer = DirectProducer;
    let mut state = ProofState::new();

    // Act：无候选即按 Unproven 收口，不得静默放行
    let verdict = match producer.produce(&logic, obligation) {
        Some(certificate) => {
            let kernel = VerificationKernel::new(&logic, &signature).expect("签名应合法");
            kernel.check(obligation, &certificate)
        }
        None => CheckVerdict::Unproven(
            crate::middle::verification::certificate::UnprovenReason::NoCandidate,
        ),
    };
    state.record(obligation.clone(), verdict);

    // Assert
    assert_eq!(
        state.summary().unproven,
        1,
        "合成不出候选的义务必须记 Unproven"
    );
    let diagnostics = state.diagnostics();
    assert_eq!(diagnostics.len(), 1, "Unproven 必须产一条诊断");
    assert_eq!(diagnostics[0].code, "E4023", "一般 Unproven 走 E4023");
}
