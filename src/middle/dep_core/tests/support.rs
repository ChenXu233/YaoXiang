//! 依赖类型核心的测试前导 — RFC-011c §5.3
//!
//! 测试直接用生产前导（core_prelude）；本模块只提供项构造助手，避免测试与生产
//! 声明各写一份（D3）。

use crate::middle::dep_core::prelude::{core_prelude, nat_term};
use crate::middle::dep_core::signature::Signature;
use crate::middle::dep_core::term::{Binder, Term};

/// 具名绑定。
pub(crate) fn named(name: &str) -> Binder {
    Binder::named(name)
}

/// 隐式绑定。
pub(crate) fn implicit(name: &str) -> Binder {
    Binder::named(name).with_implicit(true)
}

/// Nat 字面量。
pub(crate) fn nat(number: u64) -> Term {
    nat_term(number)
}

/// Vec 类型应用。
pub(crate) fn vec_type(
    element: Term,
    index: Term,
) -> Term {
    Term::apps(Term::constant("Vec"), vec![element, index])
}

/// Eq 类型应用。
pub(crate) fn eq_type(
    ty: Term,
    left: Term,
    right: Term,
) -> Term {
    Term::apps(Term::constant("Eq"), vec![ty, left, right])
}

/// 前导签名（与生产前导同源）。
pub(crate) fn prelude() -> Signature {
    core_prelude().expect("前导声明应可构建")
}
