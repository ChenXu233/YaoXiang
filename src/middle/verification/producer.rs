//! producer 出口（RFC-027 §8.2 / RFC-027b §5）
//!
//! producer 在 TCB 外；它交出的任何东西都只是候选证书，不是判定结果。
//! 原型的 [DirectProducer] 只合成结构性证明（自反相等、合取、Void 居民），
//! 合成不出来就返回 `None`，由调用方按 `Unproven` 收口——不得静默放行。

use crate::middle::dep_core::term::{ConstId, Term};

use super::certificate::Certificate;
use super::obligation::{Goal, Obligation};
use super::signature::LogicSignature;

/// producer 出口契约。
pub trait Producer {
    /// 为义务产出候选证书；无候选返回 `None`。
    fn produce(
        &self,
        signature: &LogicSignature,
        obligation: &Obligation,
    ) -> Option<Certificate>;
}

/// 直接合成器：只认结构性证明。
#[derive(Clone, Copy, Debug, Default)]
pub struct DirectProducer;

impl Producer for DirectProducer {
    fn produce(
        &self,
        signature: &LogicSignature,
        obligation: &Obligation,
    ) -> Option<Certificate> {
        let witness = match obligation.goal() {
            Goal::Prove(proposition) => obligation
                .candidate()
                .cloned()
                .or_else(|| synthesize(proposition))?,
            Goal::Check(_) => obligation.candidate().cloned()?,
        };
        Some(Certificate::new(
            signature.hash(),
            obligation.goal().clone(),
            witness,
        ))
    }
}

/// 合成结构性证明项；不认识的目标返回 `None`。
pub fn synthesize(proposition: &Term) -> Option<Term> {
    if proposition
        .as_const()
        .is_some_and(|name| name.as_str() == "Void")
    {
        return Some(Term::constant("Void.unit"));
    }
    let (head, arguments) = proposition.head_arguments();
    let head = head.as_const()?;
    match (head.as_str(), arguments.as_slice()) {
        ("Eq", [ty, left, right]) if left == right => Some(Term::apps(
            Term::constant("Eq.refl"),
            vec![(*ty).clone(), (*left).clone()],
        )),
        ("And", [left, right]) => {
            let left_proof = synthesize(left)?;
            let right_proof = synthesize(right)?;
            Some(Term::apps(
                Term::constant("And.pair"),
                vec![(*left).clone(), (*right).clone(), left_proof, right_proof],
            ))
        }
        ("Le", [left, right]) if left == right => {
            Some(Term::app(Term::constant("Le.le_n"), (*left).clone()))
        }
        _ => None,
    }
}

/// 命题头常量名（诊断/测试用）。
pub fn proposition_head(proposition: &Term) -> Option<&ConstId> {
    proposition.head_arguments().0.as_const()
}
