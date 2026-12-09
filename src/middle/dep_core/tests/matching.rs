//! match 编译测试 — RFC-011c §5.3、§5.6
//!
//! 判据：match 编译为递归子；显式动机支持依赖消去；分支按构造子声明顺序补齐；
//! 缺少/重复/未知构造子分支都要报错。

use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::elaborate::Elaborator;
use crate::middle::dep_core::matching::{Match, MatchArm};
use crate::middle::dep_core::term::{Binder, Space, Term};
use crate::middle::dep_core::CheckError;

use super::support::{eq_type, named, nat, prelude, vec_type};

fn add_of(
    left: Term,
    right: Term,
) -> Term {
    Term::apps(Term::constant("add"), vec![left, right])
}

fn nat_succ(argument: Term) -> Term {
    Term::app(Term::constant("Nat.succ"), argument)
}

fn vec_nil(element: Term) -> Term {
    Term::apps(Term::constant("Vec.nil"), vec![element])
}

fn vec_cons(
    element: Term,
    index: Term,
    head: Term,
    tail: Term,
) -> Term {
    Term::apps(Term::constant("Vec.cons"), vec![element, index, head, tail])
}

#[test]
fn test_match_on_nat_compiles_to_recursor() {
    // Arrange
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let context = Context::new().push("n", Term::constant("Nat"), false);
    let motive = Term::lam(
        Binder::anonymous(),
        Term::constant("Nat"),
        Term::constant("Bool"),
    );
    let matching = Match::new(
        "Nat",
        Term::var(0),
        Some(motive),
        vec![
            MatchArm::new("Nat.zero", Term::constant("Bool.true")),
            MatchArm::new("Nat.succ", Term::constant("Bool.false")),
        ],
    );

    // Act
    let term = elaborator
        .check_match(&context, &matching, &Term::constant("Bool"))
        .expect("match 应能编译");
    let term = elaborator
        .finish(context.len(), &term)
        .expect("不应留下元变量");

    // Assert
    let checked = elaborator
        .kernel()
        .check(&context, &term, &Term::constant("Bool"))
        .expect("内核应接受编译出的递归子");
    assert_eq!(checked.space, Some(Space::Data), "结果应是数据读数");
}

#[test]
fn test_match_infers_nondependent_motive_from_expected_type() {
    // Arrange：期望类型 Bool 不引用被消去项，动机可推成常量动机
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let context = Context::new().push("n", Term::constant("Nat"), false);
    let matching = Match::new(
        "Nat",
        Term::var(0),
        None,
        vec![
            MatchArm::new("Nat.zero", Term::constant("Bool.true")),
            MatchArm::new("Nat.succ", Term::constant("Bool.false")),
        ],
    );

    // Act
    let term = elaborator
        .check_match(&context, &matching, &Term::constant("Bool"))
        .expect("非依赖 match 应能推断动机");
    let term = elaborator
        .finish(context.len(), &term)
        .expect("不应留下元变量");

    // Assert
    elaborator
        .kernel()
        .check(&context, &term, &Term::constant("Bool"))
        .expect("内核应接受编译出的递归子");
}

#[test]
fn test_match_infer_without_motive_is_rejected() {
    // Arrange
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let context = Context::new().push("n", Term::constant("Nat"), false);
    let matching = Match::new(
        "Nat",
        Term::var(0),
        None,
        vec![
            MatchArm::new("Nat.zero", Term::constant("Bool.true")),
            MatchArm::new("Nat.succ", Term::constant("Bool.false")),
        ],
    );

    // Act
    let result = elaborator.infer_match(&context, &matching);

    // Assert
    assert!(
        matches!(result, Err(CheckError::CannotInferMatch { .. })),
        "infer 方向没有期望类型，应要求显式动机"
    );
}

#[test]
fn test_match_reports_missing_constructor_case() {
    // Arrange
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let context = Context::new().push("n", Term::constant("Nat"), false);
    let matching = Match::new(
        "Nat",
        Term::var(0),
        None,
        vec![MatchArm::new("Nat.zero", Term::constant("Bool.true"))],
    );

    // Act
    let result = elaborator.check_match(&context, &matching, &Term::constant("Bool"));

    // Assert
    assert!(
        matches!(result, Err(CheckError::MissingCase { .. })),
        "缺少构造子分支应被拒绝"
    );
}

#[test]
fn test_match_reports_duplicate_constructor_case() {
    // Arrange
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let context = Context::new().push("n", Term::constant("Nat"), false);
    let matching = Match::new(
        "Nat",
        Term::var(0),
        None,
        vec![
            MatchArm::new("Nat.zero", Term::constant("Bool.true")),
            MatchArm::new("Nat.zero", Term::constant("Bool.false")),
            MatchArm::new("Nat.succ", Term::constant("Bool.false")),
        ],
    );

    // Act
    let result = elaborator.check_match(&context, &matching, &Term::constant("Bool"));

    // Assert
    assert!(
        matches!(result, Err(CheckError::DuplicateCase { .. })),
        "重复构造子分支应被拒绝"
    );
}

#[test]
fn test_match_reports_unknown_constructor_case() {
    // Arrange：Nat 的两个分支齐全，另加一个 Bool 分支
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let context = Context::new().push("n", Term::constant("Nat"), false);
    let matching = Match::new(
        "Nat",
        Term::var(0),
        None,
        vec![
            MatchArm::new("Nat.zero", Term::constant("Bool.true")),
            MatchArm::new("Nat.succ", Term::constant("Bool.false")),
            MatchArm::new("Bool.true", Term::constant("Bool.true")),
        ],
    );

    // Act
    let result = elaborator.check_match(&context, &matching, &Term::constant("Bool"));

    // Assert
    assert!(
        matches!(result, Err(CheckError::UnknownConstructor { .. })),
        "不属于被消去族的构造子分支应被拒绝"
    );
}

#[test]
fn test_append_compiles_and_preserves_length() {
    // Arrange：Γ = (T : Type), (n m : Nat), (xs : Vec(T,n)), (ys : Vec(T,m))
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let context = Context::new()
        .push("T", Term::sort(0), false)
        .push("n", Term::constant("Nat"), false)
        .push("m", Term::constant("Nat"), false)
        .push("xs", vec_type(Term::var(2), Term::var(1)), false)
        .push("ys", vec_type(Term::var(3), Term::var(1)), false);
    let expected = vec_type(Term::var(4), add_of(Term::var(3), Term::var(2)));
    let motive = Term::lam(
        named("T1"),
        Term::sort(0),
        Term::lam(
            named("n1"),
            Term::constant("Nat"),
            Term::lam(
                named("x"),
                vec_type(Term::var(1), Term::var(0)),
                vec_type(Term::var(2), add_of(Term::var(1), Term::var(5))),
            ),
        ),
    );
    let matching = Match::new(
        "Vec",
        Term::var(1),
        Some(motive),
        vec![
            MatchArm::new("Vec.nil", Term::var(0)),
            MatchArm::new(
                "Vec.cons",
                vec_cons(
                    Term::var(8),
                    add_of(Term::var(3), Term::var(6)),
                    Term::var(2),
                    Term::var(0),
                ),
            ),
        ],
    );

    // Act
    let matched = elaborator
        .check_match(&context, &matching, &expected)
        .expect("append 的 match 应能编译");
    let matched = elaborator
        .finish(context.len(), &matched)
        .expect("不应留下元变量");

    // Assert
    let append = Term::lam(
        named("T"),
        Term::sort(0),
        Term::lam(
            named("n"),
            Term::constant("Nat"),
            Term::lam(
                named("m"),
                Term::constant("Nat"),
                Term::lam(
                    named("xs"),
                    vec_type(Term::var(2), Term::var(1)),
                    Term::lam(named("ys"), vec_type(Term::var(3), Term::var(1)), matched),
                ),
            ),
        ),
    );
    let full_ty = Term::pi(
        named("T"),
        Term::sort(0),
        Term::pi(
            named("n"),
            Term::constant("Nat"),
            Term::pi(
                named("m"),
                Term::constant("Nat"),
                Term::pi(
                    named("xs"),
                    vec_type(Term::var(2), Term::var(1)),
                    Term::pi(
                        named("ys"),
                        vec_type(Term::var(3), Term::var(1)),
                        vec_type(Term::var(4), add_of(Term::var(3), Term::var(2))),
                    ),
                ),
            ),
        ),
    );
    let empty = Context::new();
    elaborator
        .kernel()
        .check(&empty, &append, &full_ty)
        .expect("内核应接受 append 的完整定义");

    let nil = vec_nil(Term::constant("Nat"));
    let one = vec_cons(Term::constant("Nat"), nat(0), nat(0), nil.clone());
    let two = vec_cons(
        Term::constant("Nat"),
        nat(1),
        nat_succ(nat(0)),
        vec_cons(Term::constant("Nat"), nat(0), nat(0), nil),
    );
    let applied = Term::apps(
        append,
        vec![Term::constant("Nat"), nat(1), nat(2), one, two],
    );
    let inferred = elaborator
        .kernel()
        .infer(&empty, &applied)
        .expect("append 的应用类型应能推断");
    assert!(
        elaborator
            .kernel()
            .is_defeq(&empty, &inferred, &vec_type(Term::constant("Nat"), nat(3)))
            .expect("结果类型应可比较"),
        "append 应保持长度：Vec(Nat,1) + Vec(Nat,2) 的结果是 Vec(Nat,3)"
    );
}

#[test]
fn test_eq_symmetry_with_dependent_motive() {
    // Arrange：Γ = (T : Type), (a b : T), (h : Eq(T,a,b))
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let context = Context::new()
        .push("T", Term::sort(0), false)
        .push("a", Term::var(0), false)
        .push("b", Term::var(1), false)
        .push(
            "h",
            eq_type(Term::var(2), Term::var(1), Term::var(0)),
            false,
        );
    let expected = eq_type(Term::var(3), Term::var(1), Term::var(2));
    let motive = Term::lam(
        named("T1"),
        Term::sort(0),
        Term::lam(
            named("x"),
            Term::var(0),
            Term::lam(
                named("y"),
                Term::var(1),
                Term::lam(
                    named("eq"),
                    eq_type(Term::var(2), Term::var(1), Term::var(0)),
                    eq_type(Term::var(3), Term::var(1), Term::var(2)),
                ),
            ),
        ),
    );
    let matching = Match::new(
        "Eq",
        Term::var(0),
        Some(motive),
        vec![MatchArm::new(
            "Eq.refl",
            Term::apps(Term::constant("Eq.refl"), vec![Term::var(3), Term::var(2)]),
        )],
    );

    // Act
    let matched = elaborator
        .check_match(&context, &matching, &expected)
        .expect("对称性证明应能编译");
    let matched = elaborator
        .finish(context.len(), &matched)
        .expect("不应留下元变量");

    // Assert
    let symmetry = Term::lam(
        named("T"),
        Term::sort(0),
        Term::lam(
            named("a"),
            Term::var(0),
            Term::lam(
                named("b"),
                Term::var(1),
                Term::lam(
                    named("h"),
                    eq_type(Term::var(2), Term::var(1), Term::var(0)),
                    matched,
                ),
            ),
        ),
    );
    let full_ty = Term::pi(
        named("T"),
        Term::sort(0),
        Term::pi(
            named("a"),
            Term::var(0),
            Term::pi(
                named("b"),
                Term::var(1),
                Term::pi(
                    named("h"),
                    eq_type(Term::var(2), Term::var(1), Term::var(0)),
                    eq_type(Term::var(3), Term::var(1), Term::var(2)),
                ),
            ),
        ),
    );
    let empty = Context::new();
    elaborator
        .kernel()
        .check(&empty, &symmetry, &full_ty)
        .expect("内核应接受 Eq 对称性证明");
}

#[test]
fn test_match_on_empty_family_needs_no_data() {
    // Arrange：Never 没有构造子，match 只有空分支表；动机返回到 Proof
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let context = Context::new().push("n", Term::constant("Never"), false);
    let motive = Term::lam(
        Binder::anonymous(),
        Term::constant("Never"),
        Term::constant("Never"),
    );
    let matching = Match::new("Never", Term::var(0), Some(motive), Vec::new());

    // Act
    let term = elaborator
        .check_match(&context, &matching, &Term::constant("Never"))
        .expect("Never 的消去应能编译");

    // Assert
    assert!(
        matches!(term, Term::Rec(_)),
        "空族的 match 也应编译成递归子"
    );
}

#[test]
fn test_match_rejects_large_elimination_of_proof_family() {
    // Arrange：Or(Eq,Eq) 有两个构造子，动机结果取 Type 应被单例消去判据拒绝
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let proposition = eq_type(Term::constant("Nat"), nat(0), nat(0));
    let family = Term::apps(Term::constant("Or"), vec![proposition.clone(), proposition]);
    let context = Context::new().push("h", family.clone(), false);
    let motive = Term::lam(
        named("P1"),
        Term::sort(0),
        Term::lam(
            named("Q1"),
            Term::sort(0),
            Term::lam(
                named("e"),
                Term::apps(Term::constant("Or"), vec![Term::var(1), Term::var(0)]),
                Term::sort(0),
            ),
        ),
    );
    let matching = Match::new(
        "Or",
        Term::var(0),
        Some(motive),
        vec![
            MatchArm::new("Or.inl", Term::constant("Nat")),
            MatchArm::new("Or.inr", Term::constant("Nat")),
        ],
    );

    // Act
    let result = elaborator.check_match(&context, &matching, &Term::sort(0));

    // Assert
    assert!(
        matches!(result, Err(CheckError::EliminationRestriction { .. })),
        "Or 有两个构造子，不得大消去到 Type"
    );
}
