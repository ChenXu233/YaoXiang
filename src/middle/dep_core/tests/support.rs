//! 依赖类型核心的测试前导 — RFC-011c §5.3
//!
//! 提供最小前导：Nat、Eq、Vec、add、mul。所有声明都交给内核校验。

use crate::middle::dep_core::signature::{
    Constructor, Inductive, Signature, SpaceRule, Transparency,
};
use crate::middle::dep_core::term::{Binder, Space, Term, Universe};

/// 具名绑定。
pub(crate) fn named(name: &str) -> Binder {
    Binder::named(name)
}

/// 隐式绑定。
pub(crate) fn implicit(name: &str) -> Binder {
    Binder::named(name).with_implicit(true)
}

/// Nat 字面量：zero / succ(zero) / ...
pub(crate) fn nat(number: u64) -> Term {
    let mut term = Term::constant("zero");
    for _ in 0..number {
        term = Term::app(Term::constant("succ"), term);
    }
    term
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

/// 前导签名：Nat、Eq、Vec、add、mul。
pub(crate) fn prelude() -> Signature {
    let mut signature = Signature::new();
    declare_inductive(&mut signature, nat_inductive());
    declare_inductive(&mut signature, eq_inductive());
    declare_inductive(&mut signature, vec_inductive());
    declare_add(&mut signature);
    declare_mul(&mut signature);
    signature
}

fn declare_inductive(
    signature: &mut Signature,
    inductive: Inductive,
) {
    let name = inductive.family.as_str().to_string();
    signature
        .declare_inductive(inductive)
        .unwrap_or_else(|error| panic!("前导声明 {} 失败：{}", name, error));
}

fn nat_inductive() -> Inductive {
    Inductive::new(
        "Nat",
        vec![],
        vec![],
        Universe::ZERO,
        vec![
            Constructor::new("zero", vec![], vec![], vec![], vec![], vec![]),
            Constructor::new(
                "succ",
                vec![],
                vec![],
                vec![named("pred")],
                vec![Term::constant("Nat")],
                vec![],
            ),
        ],
        SpaceRule::Constant(Space::Data),
    )
}

fn eq_inductive() -> Inductive {
    Inductive::new(
        "Eq",
        vec![named("T"), named("a"), named("b")],
        vec![Term::sort(0), Term::var(0), Term::var(1)],
        Universe::ZERO,
        vec![Constructor::new(
            "refl",
            vec![implicit("T"), implicit("a")],
            vec![Term::sort(0), Term::var(0)],
            vec![],
            vec![],
            vec![Term::var(1), Term::var(0), Term::var(0)],
        )],
        SpaceRule::Constant(Space::Proof),
    )
}

fn vec_inductive() -> Inductive {
    Inductive::new(
        "Vec",
        vec![named("T"), named("n")],
        vec![Term::sort(0), Term::constant("Nat")],
        Universe::ZERO,
        vec![
            Constructor::new(
                "nil",
                vec![implicit("T")],
                vec![Term::sort(0)],
                vec![],
                vec![],
                vec![Term::var(0), Term::constant("zero")],
            ),
            Constructor::new(
                "cons",
                vec![implicit("T"), implicit("k")],
                vec![Term::sort(0), Term::constant("Nat")],
                vec![named("head"), named("tail")],
                vec![
                    Term::var(1),
                    Term::apps(Term::constant("Vec"), vec![Term::var(2), Term::var(1)]),
                ],
                vec![
                    Term::var(3),
                    Term::apps(Term::constant("succ"), vec![Term::var(2)]),
                ],
            ),
        ],
        SpaceRule::Constant(Space::Data),
    )
}

fn declare_add(signature: &mut Signature) {
    let ty = Term::pi(
        named("a"),
        Term::constant("Nat"),
        Term::pi(named("b"), Term::constant("Nat"), Term::constant("Nat")),
    );
    let body = Term::lam(
        named("a"),
        Term::constant("Nat"),
        Term::lam(
            named("b"),
            Term::constant("Nat"),
            Term::rec(
                "Nat".into(),
                Term::lam(
                    Binder::anonymous(),
                    Term::constant("Nat"),
                    Term::constant("Nat"),
                ),
                vec![
                    Term::var(1),
                    Term::lam(
                        named("pred"),
                        Term::constant("Nat"),
                        Term::lam(
                            named("ih"),
                            Term::constant("Nat"),
                            Term::app(Term::constant("succ"), Term::var(0)),
                        ),
                    ),
                ],
                Term::var(0),
            ),
        ),
    );
    signature
        .declare_definition("add", ty, body, Transparency::Transparent)
        .unwrap_or_else(|error| panic!("前导定义 add 失败：{}", error));
}

fn declare_mul(signature: &mut Signature) {
    let ty = Term::pi(
        named("a"),
        Term::constant("Nat"),
        Term::pi(named("b"), Term::constant("Nat"), Term::constant("Nat")),
    );
    let body = Term::lam(
        named("a"),
        Term::constant("Nat"),
        Term::lam(
            named("b"),
            Term::constant("Nat"),
            Term::rec(
                "Nat".into(),
                Term::lam(
                    Binder::anonymous(),
                    Term::constant("Nat"),
                    Term::constant("Nat"),
                ),
                vec![
                    Term::constant("zero"),
                    Term::lam(
                        named("pred"),
                        Term::constant("Nat"),
                        Term::lam(
                            named("ih"),
                            Term::constant("Nat"),
                            Term::apps(Term::constant("add"), vec![Term::var(3), Term::var(0)]),
                        ),
                    ),
                ],
                Term::var(0),
            ),
        ),
    );
    signature
        .declare_definition("mul", ty, body, Transparency::Transparent)
        .unwrap_or_else(|error| panic!("前导定义 mul 失败：{}", error));
}
