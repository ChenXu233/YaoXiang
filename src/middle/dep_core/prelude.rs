//! 核心前导：RFC-011c §4.4–§4.6 的最小词汇
//!
//! 前导只登记[声明](Signature)，不做任何判定；每条声明都要经过内核校验（TCB-1）。
//! 归纳族的头部参数全部按索引处理；构造子的自由索引变量隐式量化。
//! Int(w)/Float(w) 是不同的类型构造子（D2 的边界：核心不做宽度算术）。

use crate::middle::dep_core::error::CheckError;
use crate::middle::dep_core::signature::{
    Constructor, Inductive, Signature, SpaceRule, Transparency,
};
use crate::middle::dep_core::term::{Binder, FieldType, Space, Term, Universe};

/// 具名绑定。
fn named(name: &str) -> Binder {
    Binder::named(name)
}

/// 隐式绑定。
fn implicit(name: &str) -> Binder {
    Binder::named(name).with_implicit(true)
}

/// 类型宇宙 Type_0。
fn sort0() -> Term {
    Term::sort(0)
}

/// Nat 类型。
fn nat_type() -> Term {
    Term::constant("Nat")
}

/// 以 Nat 的 succ 编码的数值项。
pub fn nat_term(number: u64) -> Term {
    let mut term = Term::constant("Nat.zero");
    for _ in 0..number {
        term = Term::app(Term::constant("Nat.succ"), term);
    }
    term
}

/// Nat 类型（前导的索引类型）。
pub fn nat_type_term() -> Term {
    nat_type()
}

/// Int(w)：宽度不同的整数是不同的类型构造子。
pub fn int_type(width: u64) -> Term {
    Term::app(Term::constant("Int"), nat_term(width))
}

/// Float(w)。
pub fn float_type(width: u64) -> Term {
    Term::app(Term::constant("Float"), nat_term(width))
}

/// 前导签名：Nat/Bool/Never/Void/List/Option/Vec/Fin/Le/Eq/And/Or/Exists/
/// ExistsI/Sigma/Int/Float/Char 与 add/mul。
pub fn core_prelude() -> Result<Signature, CheckError> {
    let mut signature = Signature::new();
    signature.declare_inductive(nat_inductive())?;
    signature.declare_inductive(bool_inductive())?;
    signature.declare_inductive(never_inductive())?;
    signature.declare_inductive(void_inductive())?;
    signature.declare_inductive(list_inductive())?;
    signature.declare_inductive(option_inductive())?;
    signature.declare_inductive(vec_inductive())?;
    signature.declare_inductive(fin_inductive())?;
    signature.declare_inductive(le_inductive())?;
    signature.declare_inductive(eq_inductive())?;
    signature.declare_inductive(and_inductive())?;
    signature.declare_inductive(or_inductive())?;
    signature.declare_inductive(exists_inductive())?;
    signature.declare_inductive(exists_i_inductive())?;

    signature.declare_axiom("Int", numeric_type(), Some(Space::Data))?;
    signature.declare_axiom("Float", numeric_type(), Some(Space::Data))?;
    signature.declare_axiom("Char", sort0(), Some(Space::Data))?;

    signature.declare_definition(
        "Sigma",
        sigma_type(),
        sigma_body(),
        Transparency::Transparent,
    )?;
    signature.declare_definition(
        "add",
        binary_nat_function(),
        add_body(),
        Transparency::Transparent,
    )?;
    signature.declare_definition(
        "mul",
        binary_nat_function(),
        mul_body(),
        Transparency::Transparent,
    )?;
    Ok(signature)
}

fn numeric_type() -> Term {
    Term::pi(named("w"), nat_type(), sort0())
}

fn binary_nat_function() -> Term {
    Term::pi(
        named("a"),
        nat_type(),
        Term::pi(named("b"), nat_type(), nat_type()),
    )
}

fn nat_inductive() -> Inductive {
    Inductive::new(
        "Nat",
        vec![],
        vec![],
        Universe::ZERO,
        vec![
            Constructor::new("Nat.zero", vec![], vec![], vec![], vec![], vec![]),
            Constructor::new(
                "Nat.succ",
                vec![],
                vec![],
                vec![named("pred")],
                vec![nat_type()],
                vec![],
            ),
        ],
        SpaceRule::Constant(Space::Data),
    )
}

fn bool_inductive() -> Inductive {
    Inductive::new(
        "Bool",
        vec![],
        vec![],
        Universe::ZERO,
        vec![
            Constructor::new("Bool.true", vec![], vec![], vec![], vec![], vec![]),
            Constructor::new("Bool.false", vec![], vec![], vec![], vec![], vec![]),
        ],
        SpaceRule::Constant(Space::Data),
    )
}

fn never_inductive() -> Inductive {
    Inductive::new(
        "Never",
        vec![],
        vec![],
        Universe::ZERO,
        vec![],
        SpaceRule::Constant(Space::Proof),
    )
}

fn void_inductive() -> Inductive {
    Inductive::new(
        "Void",
        vec![],
        vec![],
        Universe::ZERO,
        vec![Constructor::new(
            "Void.unit",
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
        )],
        SpaceRule::Constant(Space::Proof),
    )
}

fn list_inductive() -> Inductive {
    Inductive::new(
        "List",
        vec![named("T")],
        vec![sort0()],
        Universe::ZERO,
        vec![
            Constructor::new(
                "List.nil",
                vec![implicit("T")],
                vec![sort0()],
                vec![],
                vec![],
                vec![Term::var(0)],
            ),
            Constructor::new(
                "List.cons",
                vec![implicit("T")],
                vec![sort0()],
                vec![named("head"), named("tail")],
                vec![
                    Term::var(0),
                    Term::app(Term::constant("List"), Term::var(1)),
                ],
                vec![Term::var(2)],
            ),
        ],
        SpaceRule::Constant(Space::Data),
    )
}

fn option_inductive() -> Inductive {
    Inductive::new(
        "Option",
        vec![named("T")],
        vec![sort0()],
        Universe::ZERO,
        vec![
            Constructor::new(
                "Option.none",
                vec![implicit("T")],
                vec![sort0()],
                vec![],
                vec![],
                vec![Term::var(0)],
            ),
            Constructor::new(
                "Option.some",
                vec![implicit("T")],
                vec![sort0()],
                vec![named("value")],
                vec![Term::var(0)],
                vec![Term::var(1)],
            ),
        ],
        SpaceRule::Constant(Space::Data),
    )
}

fn vec_inductive() -> Inductive {
    Inductive::new(
        "Vec",
        vec![named("T"), named("n")],
        vec![sort0(), nat_type()],
        Universe::ZERO,
        vec![
            Constructor::new(
                "Vec.nil",
                vec![implicit("T")],
                vec![sort0()],
                vec![],
                vec![],
                vec![Term::var(0), Term::constant("Nat.zero")],
            ),
            Constructor::new(
                "Vec.cons",
                vec![implicit("T"), implicit("k")],
                vec![sort0(), nat_type()],
                vec![named("head"), named("tail")],
                vec![
                    Term::var(1),
                    Term::apps(Term::constant("Vec"), vec![Term::var(2), Term::var(1)]),
                ],
                vec![
                    Term::var(3),
                    Term::app(Term::constant("Nat.succ"), Term::var(2)),
                ],
            ),
        ],
        SpaceRule::Constant(Space::Data),
    )
}

fn fin_inductive() -> Inductive {
    Inductive::new(
        "Fin",
        vec![named("n")],
        vec![nat_type()],
        Universe::ZERO,
        vec![
            Constructor::new(
                "Fin.fzero",
                vec![implicit("k")],
                vec![nat_type()],
                vec![],
                vec![],
                vec![Term::app(Term::constant("Nat.succ"), Term::var(0))],
            ),
            Constructor::new(
                "Fin.fsucc",
                vec![implicit("k")],
                vec![nat_type()],
                vec![named("smaller")],
                vec![Term::app(Term::constant("Fin"), Term::var(0))],
                vec![Term::app(Term::constant("Nat.succ"), Term::var(1))],
            ),
        ],
        SpaceRule::Constant(Space::Data),
    )
}

fn le_inductive() -> Inductive {
    Inductive::new(
        "Le",
        vec![named("a"), named("b")],
        vec![nat_type(), nat_type()],
        Universe::ZERO,
        vec![
            Constructor::new(
                "Le.le_n",
                vec![implicit("a")],
                vec![nat_type()],
                vec![],
                vec![],
                vec![Term::var(0), Term::var(0)],
            ),
            Constructor::new(
                "Le.le_s",
                vec![implicit("a"), implicit("k")],
                vec![nat_type(), nat_type()],
                vec![named("smaller")],
                vec![Term::apps(
                    Term::constant("Le"),
                    vec![Term::var(1), Term::var(0)],
                )],
                vec![
                    Term::var(2),
                    Term::app(Term::constant("Nat.succ"), Term::var(1)),
                ],
            ),
        ],
        SpaceRule::Constant(Space::Proof),
    )
}

fn eq_inductive() -> Inductive {
    Inductive::new(
        "Eq",
        vec![named("T"), named("a"), named("b")],
        vec![sort0(), Term::var(0), Term::var(1)],
        Universe::ZERO,
        vec![Constructor::new(
            "Eq.refl",
            vec![implicit("T"), implicit("a")],
            vec![sort0(), Term::var(0)],
            vec![],
            vec![],
            vec![Term::var(1), Term::var(0), Term::var(0)],
        )],
        SpaceRule::Constant(Space::Proof),
    )
}

fn and_inductive() -> Inductive {
    Inductive::new(
        "And",
        vec![named("P"), named("Q")],
        vec![sort0(), sort0()],
        Universe::ZERO,
        vec![Constructor::new(
            "And.pair",
            vec![implicit("P"), implicit("Q")],
            vec![sort0(), sort0()],
            vec![named("left"), named("right")],
            vec![Term::var(1), Term::var(1)],
            vec![Term::var(3), Term::var(2)],
        )],
        SpaceRule::JoinArgs(vec![0, 1]),
    )
}

fn or_inductive() -> Inductive {
    Inductive::new(
        "Or",
        vec![named("P"), named("Q")],
        vec![sort0(), sort0()],
        Universe::ZERO,
        vec![
            Constructor::new(
                "Or.inl",
                vec![implicit("P"), implicit("Q")],
                vec![sort0(), sort0()],
                vec![named("left")],
                vec![Term::var(1)],
                vec![Term::var(2), Term::var(1)],
            ),
            Constructor::new(
                "Or.inr",
                vec![implicit("P"), implicit("Q")],
                vec![sort0(), sort0()],
                vec![named("right")],
                vec![Term::var(0)],
                vec![Term::var(2), Term::var(1)],
            ),
        ],
        SpaceRule::JoinArgs(vec![0, 1]),
    )
}

fn exists_inductive() -> Inductive {
    Inductive::new(
        "Exists",
        vec![named("T"), named("P")],
        vec![
            sort0(),
            Term::pi(Binder::anonymous(), Term::var(0), sort0()),
        ],
        Universe::ZERO,
        vec![Constructor::new(
            "Exists.pack",
            vec![implicit("T"), implicit("P")],
            vec![
                sort0(),
                Term::pi(Binder::anonymous(), Term::var(0), sort0()),
            ],
            vec![named("witness"), named("proof")],
            vec![Term::var(1), Term::app(Term::var(1), Term::var(0))],
            vec![Term::var(3), Term::var(2)],
        )],
        SpaceRule::Constant(Space::Proof),
    )
}

fn exists_i_inductive() -> Inductive {
    Inductive::new(
        "ExistsI",
        vec![named("T"), named("P"), named("w")],
        vec![
            sort0(),
            Term::pi(Binder::anonymous(), Term::var(0), sort0()),
            Term::var(1),
        ],
        Universe::ZERO,
        vec![Constructor::new(
            "ExistsI.mk",
            vec![implicit("T"), implicit("P"), implicit("w")],
            vec![
                sort0(),
                Term::pi(Binder::anonymous(), Term::var(0), sort0()),
                Term::var(1),
            ],
            vec![named("proof")],
            vec![Term::app(Term::var(1), Term::var(0))],
            vec![Term::var(3), Term::var(2), Term::var(1)],
        )],
        SpaceRule::Constant(Space::Proof),
    )
}

fn sigma_type() -> Term {
    Term::pi(
        named("A"),
        sort0(),
        Term::pi(
            named("B"),
            Term::pi(Binder::anonymous(), Term::var(0), sort0()),
            sort0(),
        ),
    )
}

fn sigma_body() -> Term {
    Term::lam(
        named("A"),
        sort0(),
        Term::lam(
            named("B"),
            Term::pi(Binder::anonymous(), Term::var(0), sort0()),
            Term::record_type(vec![
                FieldType::new("fst", Term::var(1)),
                FieldType::new("snd", Term::app(Term::var(1), Term::var(0))),
            ]),
        ),
    )
}

fn add_body() -> Term {
    let motive = Term::lam(Binder::anonymous(), nat_type(), nat_type());
    let zero_case = Term::var(0);
    let succ_case = Term::lam(
        named("pred"),
        nat_type(),
        Term::lam(
            named("ih"),
            nat_type(),
            Term::app(Term::constant("Nat.succ"), Term::var(0)),
        ),
    );
    Term::lam(
        named("a"),
        nat_type(),
        Term::lam(
            named("b"),
            nat_type(),
            Term::rec(
                "Nat".into(),
                motive,
                vec![zero_case, succ_case],
                Term::var(1),
            ),
        ),
    )
}

fn mul_body() -> Term {
    let motive = Term::lam(Binder::anonymous(), nat_type(), nat_type());
    let zero_case = Term::constant("Nat.zero");
    let succ_case = Term::lam(
        named("pred"),
        nat_type(),
        Term::lam(
            named("ih"),
            nat_type(),
            Term::apps(Term::constant("add"), vec![Term::var(2), Term::var(0)]),
        ),
    );
    Term::lam(
        named("a"),
        nat_type(),
        Term::lam(
            named("b"),
            nat_type(),
            Term::rec(
                "Nat".into(),
                motive,
                vec![zero_case, succ_case],
                Term::var(1),
            ),
        ),
    )
}
