//! Π/Σ 核心语料 — RFC-011c §4.4、§4.8、§5.3
//!
//! 每个用例是一段手写 core 程序：先由内核检查，再断言关键类型。
//! 覆盖 List 的结构归纳、Sigma 的依赖记录、Fin 的索引统一。

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::elaborate::Elaborator;
use crate::middle::dep_core::matching::{Match, MatchArm};
use crate::middle::dep_core::term::{FieldValue, Term};

use super::support::{named, nat, prelude};

fn list_type(element: Term) -> Term {
    Term::app(Term::constant("List"), element)
}

fn sigma_type(
    first: Term,
    second: Term,
) -> Term {
    Term::apps(Term::constant("Sigma"), vec![first, second])
}

fn fin_type(index: Term) -> Term {
    Term::app(Term::constant("Fin"), index)
}

#[test]
fn test_corpus_list_length_by_structural_induction() {
    // Arrange：length : (T : Type) -> List(T) -> Nat
    let signature = prelude();
    let mut elaborator = Elaborator::new(&signature).expect("elaborator 应能建立");
    let context =
        Context::new()
            .push("T", Term::sort(0), false)
            .push("xs", list_type(Term::var(0)), false);
    let motive = Term::lam(
        named("T1"),
        Term::sort(0),
        Term::lam(named("xs1"), list_type(Term::var(0)), Term::constant("Nat")),
    );
    let matching = Match::new(
        "List",
        Term::var(0),
        Some(motive),
        vec![
            MatchArm::new("List.nil", Term::constant("Nat.zero")),
            MatchArm::new(
                "List.cons",
                Term::app(Term::constant("Nat.succ"), Term::var(0)),
            ),
        ],
    );

    // Act
    let matched = elaborator
        .check_match(&context, &matching, &Term::constant("Nat"))
        .expect("length 的 match 应能编译");
    let matched = elaborator
        .finish(context.len(), &matched)
        .expect("不应留下元变量");

    // Assert
    let length = Term::lam(
        named("T"),
        Term::sort(0),
        Term::lam(named("xs"), list_type(Term::var(0)), matched),
    );
    let full_ty = Term::pi(
        named("T"),
        Term::sort(0),
        Term::pi(named("xs"), list_type(Term::var(0)), Term::constant("Nat")),
    );
    let empty = Context::new();
    elaborator
        .kernel()
        .check(&empty, &length, &full_ty)
        .expect("内核应接受 List 长度函数");
}

#[test]
fn test_corpus_sigma_record_and_projection() {
    // Arrange：Sigma(Nat, λ x. Nat) 的记录值与投影
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let empty = Context::new();
    let family = sigma_type(
        Term::constant("Nat"),
        Term::lam(named("x"), Term::constant("Nat"), Term::constant("Nat")),
    );
    let value = Term::record(vec![
        FieldValue::new("fst", nat(0)),
        FieldValue::new("snd", nat(1)),
    ]);

    // Act
    let checked = kernel
        .check(&empty, &value, &family)
        .expect("Sigma 的记录值应通过检查");
    let context = Context::new().push("pair", family.clone(), false);
    let first = kernel
        .infer(&context, &Term::proj(Term::var(0), 0))
        .expect("Sigma 的 fst 投影应能推断");

    // Assert
    assert_eq!(checked.ty, family, "记录值的类型应是 Sigma 的应用");
    assert_eq!(first, Term::constant("Nat"), "fst 的类型应是 Nat");
}

#[test]
fn test_corpus_fin_index_unification() {
    // Arrange：Fin(3) 的居民 fsuc(fzero)
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let empty = Context::new();
    let zero = Term::apps(Term::constant("Fin.fzero"), vec![nat(1)]);
    let one = Term::apps(Term::constant("Fin.fsucc"), vec![nat(2), zero]);

    // Act
    let checked = kernel.check(&empty, &one, &fin_type(nat(3)));

    // Assert
    assert!(
        checked.is_ok(),
        "fsucc(fzero) 应能统一到 Fin(3)：{:?}",
        checked.err()
    );
}

#[test]
fn test_corpus_option_constructor_checks_against_family() {
    // Arrange：Option(Nat).some(0)
    let signature = prelude();
    let kernel = Kernel::new(&signature).expect("前导应通过内核校验");
    let empty = Context::new();
    let option = Term::app(Term::constant("Option"), Term::constant("Nat"));
    let some = Term::apps(
        Term::constant("Option.some"),
        vec![Term::constant("Nat"), nat(0)],
    );

    // Act
    let checked = kernel.check(&empty, &some, &option);

    // Assert
    assert!(
        checked.is_ok(),
        "Option(Nat).some(0) 应通过检查：{:?}",
        checked.err()
    );
}
