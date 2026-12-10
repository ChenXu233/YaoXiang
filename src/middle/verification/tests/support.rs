//! 验证层原型的测试前导 — RFC-011c §4.4、RFC-027 §4
//!
//! 测试直接使用生产前导（core_prelude）；本模块只提供项构造助手，避免测试与
//! 生产声明各写一份（禁令三 A）。

use crate::middle::dep_core::prelude::{core_prelude, nat_term};
use crate::middle::dep_core::signature::{Signature, Transparency};
use crate::middle::dep_core::term::{Binder, FieldType, FieldValue, Term};
use crate::middle::verification::signature::LogicSignature;
use crate::util::span::{Position, Span};

/// 具名绑定。
pub(crate) fn named(name: &str) -> Binder {
    Binder::named(name)
}

/// Nat 类型。
pub(crate) fn nat_type() -> Term {
    Term::constant("Nat")
}

/// Nat 字面量。
pub(crate) fn nat(number: u64) -> Term {
    nat_term(number)
}

/// Eq 类型应用。
pub(crate) fn eq_type(
    ty: Term,
    left: Term,
    right: Term,
) -> Term {
    Term::apps(Term::constant("Eq"), vec![ty, left, right])
}

/// And 类型应用。
pub(crate) fn and_type(
    left: Term,
    right: Term,
) -> Term {
    Term::apps(Term::constant("And"), vec![left, right])
}

/// 记录类型。
pub(crate) fn record_type(fields: Vec<(&str, Term)>) -> Term {
    Term::record_type(
        fields
            .into_iter()
            .map(|(name, ty)| FieldType::new(name, ty))
            .collect(),
    )
}

/// 记录值。
pub(crate) fn record(fields: Vec<(&str, Term)>) -> Term {
    Term::record(
        fields
            .into_iter()
            .map(|(name, value)| FieldValue::new(name, value))
            .collect(),
    )
}

/// 测试用源码位置。
pub(crate) fn span() -> Span {
    Span::new(Position::new(1, 1), Position::new(1, 10))
}

/// 前导签名。
pub(crate) fn prelude() -> Signature {
    core_prelude().expect("前导声明应可构建")
}

/// 空公理白名单的逻辑签名。
pub(crate) fn empty_logic() -> LogicSignature {
    LogicSignature::of_axioms(Vec::new())
}

/// 规则 1 的签名：Money 记录类型 + Positive 类型族。
pub(crate) fn rule_signature() -> Signature {
    let mut signature = prelude();
    signature
        .declare_definition(
            "Money",
            Term::sort(0),
            record_type(vec![("amount", nat_type()), ("currency", nat_type())]),
            Transparency::Transparent,
        )
        .expect("Money 记录类型应能登记");
    signature
        .declare_definition(
            "Positive",
            Term::pi(named("x"), nat_type(), Term::sort(0)),
            Term::lam(
                named("x"),
                nat_type(),
                eq_type(nat_type(), Term::var(0), Term::var(0)),
            ),
            Transparency::Transparent,
        )
        .expect("Positive 类型族应能登记");
    signature
}
